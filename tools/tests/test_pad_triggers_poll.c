/* ps3recomp patch 4030: when a DualSense is sent a trigger effect, and what the title sees of the trigger. Off sends
 * nothing at all; a feel goes out once, at most every 40 ms, to the controllers that feed its port; a title that stops
 * asking for 250 ms gets loose triggers; so do an option turned off, a port closed and a program that ends.
 *
 * Built by test_pad_triggers_poll.sh against the patched tree. No controller: the test defines the SDL calls the
 * backend makes (they take precedence over libSDL2's) and the clock. */
#define _GNU_SOURCE
#define SDL_MAIN_HANDLED
#include <dlfcn.h>
#include <time.h>
static int fake_clock(clockid_t c, struct timespec* t);
static void* fake_dlsym(void* self, const char* name);
#define clock_gettime fake_clock
#define dlsym fake_dlsym
#include "cellPad.c"   /* from the patched tree, -I $PS3RECOMP_DIR/libs/input */
#undef clock_gettime
#undef dlsym
#include <stdio.h>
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

/* ---- the made-up SDL: a clock and two controllers ---- */
static unsigned long long s_ms = 1000;
static int fake_clock(clockid_t c, struct timespec* t)
{
    (void)c;
    t->tv_sec = (time_t)(s_ms / 1000);
    t->tv_nsec = (long)(s_ms % 1000) * 1000000;
    return 0;
}
typedef struct {
    int there, open, id, type, refuses;
    int lt, rt;              /* percent */
    int effects, rumbles;
    Uint8 last[47];
    unsigned long long at;   /* the last effect's time */
} Pad;
static Pad s_pad[2];
static Uint16 s_firmware = 0x0224;
static int s_old_sdl;        /* without the two newer calls */
static int s_next_id = 1, s_changed;
#define PAD(g) ((Pad*)(g))
/* what the device list shows: the pads there, in order */
static Pad* listed(int idx) { for (int i = 0; i < 2; i++) if (s_pad[i].there && idx-- == 0) return &s_pad[i]; return NULL; }

int SDL_NumJoysticks(void) { return s_pad[0].there + s_pad[1].there; }
SDL_bool SDL_IsGameController(int i) { return listed(i) ? SDL_TRUE : SDL_FALSE; }
SDL_JoystickID SDL_JoystickGetDeviceInstanceID(int i) { return listed(i) ? listed(i)->id : -1; }
SDL_JoystickGUID SDL_JoystickGetDeviceGUID(int i) { SDL_JoystickGUID g; memset(&g, (int)(listed(i) - s_pad) + 1, sizeof g); return g; }
SDL_GameController* SDL_GameControllerOpen(int i) { listed(i)->open = 1; return (SDL_GameController*)listed(i); }
void SDL_GameControllerClose(SDL_GameController* g) { PAD(g)->open = 0; }
SDL_bool SDL_GameControllerGetAttached(SDL_GameController* g) { return PAD(g)->there ? SDL_TRUE : SDL_FALSE; }
SDL_GameControllerType SDL_GameControllerGetType(SDL_GameController* g) { return (SDL_GameControllerType)PAD(g)->type; }
Uint16 SDL_GameControllerGetVendor(SDL_GameController* g) { return PAD(g)->type == SDL_CONTROLLER_TYPE_PS5 ? 0x054C : 0x045E; }
const char* SDL_GameControllerName(SDL_GameController* g) { (void)g; return "Fake"; }
SDL_bool SDL_GameControllerHasLED(SDL_GameController* g) { (void)g; return SDL_FALSE; }
int SDL_GameControllerSetLED(SDL_GameController* g, Uint8 r, Uint8 gr, Uint8 b) { (void)g; (void)r; (void)gr; (void)b; return 0; }
SDL_bool SDL_GameControllerHasRumble(SDL_GameController* g) { (void)g; return SDL_TRUE; }
void SDL_GameControllerSetPlayerIndex(SDL_GameController* g, int i) { (void)g; (void)i; }
int SDL_GameControllerRumble(SDL_GameController* g, Uint16 a, Uint16 b, Uint32 ms) { (void)a; (void)b; (void)ms; PAD(g)->rumbles++; return 0; }
Uint8 SDL_GameControllerGetButton(SDL_GameController* g, SDL_GameControllerButton b) { (void)g; (void)b; return 0; }
Sint16 SDL_GameControllerGetAxis(SDL_GameController* g, SDL_GameControllerAxis a)
{
    const int v = a == SDL_CONTROLLER_AXIS_TRIGGERLEFT ? PAD(g)->lt : a == SDL_CONTROLLER_AXIS_TRIGGERRIGHT ? PAD(g)->rt : 0;
    return (Sint16)((v * 32767 + 99) / 100);
}
static int send_effect(SDL_GameController* g, const void* data, int size)
{
    Pad* p = PAD(g);
    if (!p->open) { fprintf(stderr, "FAIL: an effect for a closed controller\n"); exit(1); }
    if (p->refuses) { p->refuses++; return -1; }
    if (size != 47) { fprintf(stderr, "FAIL: a packet of %d bytes\n", size); exit(1); }
    memcpy(p->last, data, 47);
    p->effects++;
    p->at = s_ms;
    return 0;
}
static Uint16 get_firmware(SDL_GameController* g) { (void)g; return s_firmware; }
/* the calls cellPad looks up by name: patch 4030's two, and those of a tree that looks up the other newer ones too */
static void* fake_dlsym(void* self, const char* name)
{
    (void)self;
    if (!strcmp(name, "SDL_GameControllerSendEffect")) return s_old_sdl ? NULL : (void*)send_effect;
    if (!strcmp(name, "SDL_GameControllerGetFirmwareVersion")) return s_old_sdl ? NULL : (void*)get_firmware;
    if (!strcmp(name, "SDL_GameControllerGetType")) return (void*)SDL_GameControllerGetType;
    if (!strcmp(name, "SDL_GameControllerHasLED")) return (void*)SDL_GameControllerHasLED;
    if (!strcmp(name, "SDL_GameControllerSetLED")) return (void*)SDL_GameControllerSetLED;
    if (!strcmp(name, "SDL_GameControllerHasRumble")) return (void*)SDL_GameControllerHasRumble;
    if (!strcmp(name, "SDL_GameControllerSetPlayerIndex")) return (void*)SDL_GameControllerSetPlayerIndex;
    return NULL;
}
int SDL_PeepEvents(SDL_Event* ev, int n, SDL_eventaction a, Uint32 lo, Uint32 hi)
{
    (void)n; (void)a; (void)lo; (void)hi;
    if (!s_changed) return 0;
    s_changed = 0;
    ev[0].type = SDL_CONTROLLERDEVICEADDED;
    return 1;
}
Uint32 SDL_WasInit(Uint32 flags) { return flags; }   /* started already */
int SDL_InitSubSystem(Uint32 flags) { (void)flags; return 0; }
SDL_bool SDL_SetHint(const char* n, const char* v) { (void)n; (void)v; return SDL_TRUE; }
const char* SDL_GetError(void) { return "That operation is not supported"; }
void SDL_Delay(Uint32 ms) { s_ms += ms; }
void SDL_GameControllerUpdate(void) {}
const Uint8* SDL_GetKeyboardState(int* n) { static Uint8 keys[SDL_NUM_SCANCODES]; if (n) *n = SDL_NUM_SCANCODES; return keys; }
SDL_Window* SDL_GetKeyboardFocus(void) { return NULL; }
SDL_Window* SDL_GetMouseFocus(void) { return NULL; }
Uint32 SDL_GetMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }
Uint32 SDL_GetRelativeMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }
SDL_bool SDL_GetRelativeMouseMode(void) { return SDL_FALSE; }

/* ---- the checks ---- */
static int fails;
static void check(int ok, const char* what)
{
    if (ok) printf("ok   %s\n", what);
    else { fails++; fprintf(stderr, "FAIL %s (pad 0: %d effects, kinds L2 %02X R2 %02X; pad 1: %d, %02X %02X)\n", what,
                            s_pad[0].effects, s_pad[0].last[21], s_pad[0].last[10],
                            s_pad[1].effects, s_pad[1].last[21], s_pad[1].last[10]); }
}
static const PadFeel none = { 0 }, shot = { PAD_FEEL_SHOT, 3, 5, 5, 0, 1 }, buzz = { PAD_FEEL_BUZZ, 2, 0, 4, 12, 1 },
                     pedal = { PAD_FEEL_PEDAL, 1, 0, 4, 0, 0 };
static const PadFeel* s_say[2][2];   /* what the title says each port's L2, R2 feel like; NULL = it says nothing */
static void polls(int n)   /* 5 ms each, the title's tick with each */
{
    while (n-- > 0) {
        s_ms += 5;
        for (int p = 0; p < 2; p++) if (s_say[p][0]) pad_set_trigger_feel(p, s_say[p][0], s_say[p][1]);
        pad_poll_backend();
    }
}
static void say(int port, const PadFeel* l, const PadFeel* r) { s_say[port][0] = l; s_say[port][1] = r; }
static void plug(int i, int type) { s_pad[i].there = 1; s_pad[i].id = s_next_id++; s_pad[i].type = type; s_changed = 1; }
static void unplug(int i) { s_pad[i].there = 0; }
static void count_anew(void) { s_pad[0].effects = s_pad[1].effects = 0; }
static int kinds(int i, int l2, int r2) { return s_pad[i].last[21] == l2 && s_pad[i].last[10] == r2; }
static int r2(int port) { return (s_host_state[port].buttons & CELL_PAD_CTRL_R2) != 0; }
static int pull(int percent) { s_pad[0].rt = percent; polls(1); return r2(0); }

int main(void)
{
    vm_base = mmap(NULL, 0x10000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    plug(0, SDL_CONTROLLER_TYPE_PS5);
    if (vm_base == MAP_FAILED || cellPadInit(4) != CELL_OK) { fprintf(stderr, "FAIL: setup\n"); return 1; }
    s_pad_merge = 1;

    /* off */
    say(0, &none, &shot);
    polls(100);
    check(s_pad[0].effects == 0, "off: nothing is sent, whatever the title says");
    check(!pull(9) && pull(10) && s_host_state[0].trigger_r2 == pad_sdl_trigger_to_u8(3277) && !pull(0),
          "off: the trigger is pressed where it always was, with its own value");
    check(pad_triggers_off_wait(150) == 0 && s_pad[0].effects == 0, "off: nothing to let go of at the end");

    /* an SDL without the calls, then one with them */
    s_old_sdl = 1;
    pad_set_trigger_strength(2);
    polls(100);
    check(s_pad[0].effects == 0 && s_trig[0].failed == PAD_TRIG_TRIES, "an SDL older than the call: no effect, no crash");
    check(pull(20) && !pull(0), "... and the trigger's press point stays");
    s_old_sdl = 0;
    unplug(0); polls(2); plug(0, SDL_CONTROLLER_TYPE_PS5);

    /* on */
    say(0, NULL, NULL); s_ms += 1000;
    polls(100);
    check(s_pad[0].effects == 1 && kinds(0, 5, 5), "on, before play: one loose packet, which clears what a crash left");
    count_anew(); say(0, &none, &shot);
    polls(100);
    check(s_pad[0].effects == 1 && kinds(0, 5, 0x25), "the same feel for 100 polls is one packet");
    check(s_pad[0].last[0] == 0x0C, "... that says nothing about motors that rest");
    unsigned long long t0 = s_pad[0].at;
    s_ms = t0 + 1000; say(0, &none, &buzz); polls(1);
    t0 = s_pad[0].at; say(0, &none, &shot); polls(1);
    check(s_pad[0].effects == 2 && kinds(0, 5, 0x26), "a change 5 ms after a packet waits");
    polls(20);
    check(s_pad[0].effects == 3 && kinds(0, 5, 0x25) && s_pad[0].at - t0 == 40, "... until 40 ms have passed");
    count_anew();
    for (int i = 0; i < 200; i++) { say(0, &pedal, i & 1 ? &shot : &buzz); polls(1); }
    check(s_pad[0].effects <= 1000 / 40 + 1, "a title that changes its mind every 5 ms: 25 packets a second");

    /* the motors */
    say(0, &none, &shot); polls(20);
    s_rumble[0].lo = 0x8000; s_rumble[0].hi = 0x4000;
    say(0, &none, &buzz); polls(20);
    check(s_pad[0].last[0] == 0x0E && s_pad[0].last[2] == 0x40 && s_pad[0].last[3] == 0x80 && s_pad[0].last[38] == 4,
          "a packet while the motors run repeats them, in the firmware's way");
    s_rumble[0].lo = s_rumble[0].hi = 0;

    /* the press point */
    say(0, &none, &shot); polls(20);
    check(!pull(40) && s_host_state[0].trigger_r2 == 0, "shot 3 to 5: not pressed at 40 %");
    check(pull(50) && s_host_state[0].trigger_r2 > 120, "... pressed at 50 %");
    check(pull(26) && !pull(24) && !pull(40) && pull(100) && !pull(0), "... held to 26 %, let go at 24 %");
    say(0, &none, &none); polls(2);
    check(pull(20) && pull(30), "loose: the pad's own press point");
    say(0, &none, &shot); polls(20);
    check(pull(30) && !pull(20), "a trigger held while the feel comes stays pressed until it is let go");
    pull(0);

    /* the title stops asking */
    polls(20); count_anew();
    say(0, NULL, NULL); polls(45);
    check(s_pad[0].effects == 0, "no call for 225 ms: still felt");
    polls(10);
    check(s_pad[0].effects == 1 && kinds(0, 5, 5), "no call for 250 ms: one loose packet");
    check(pull(20) && !pull(0), "... and the pad's own press point");

    /* unplugged and back; the option off */
    say(0, &none, &shot); polls(20);
    unplug(0); polls(5); count_anew(); plug(0, SDL_CONTROLLER_TYPE_PS5);
    say(0, NULL, NULL); s_ms += 300; polls(5);
    check(s_pad[0].effects == 1 && kinds(0, 5, 5), "unplugged and back: one loose packet");
    say(0, &none, &shot); polls(20);
    check(s_pad[0].effects == 2 && kinds(0, 5, 0x25), "... then the feel");
    count_anew(); pad_set_trigger_strength(0); polls(100);
    check(s_pad[0].effects == 1 && kinds(0, 5, 5), "the option turned off: loose, once");
    check(pull(10) && !pull(0), "... and the trigger as it always was");

    /* two controllers */
    pad_set_trigger_strength(2); plug(1, SDL_CONTROLLER_TYPE_PS5); polls(20);
    check(kinds(0, 5, 0x25) && kinds(1, 5, 0x25), "any controller is player 1: both get port 0's feel");
    say(1, &pedal, &buzz); pad_set_players(2); polls(20);
    check(kinds(0, 5, 0x25) && kinds(1, 0x21, 0x26), "two players: each controller its own");
    pad_set_players(1); say(1, NULL, NULL);
    unplug(1); polls(5); plug(1, SDL_CONTROLLER_TYPE_XBOXONE); count_anew(); polls(50);
    check(s_pad[1].effects == 0, "an Xbox controller is sent nothing");
    s_pad[1].rt = 20; s_pad[0].rt = 0; polls(1);
    check(r2(0), "... and its trigger is pressed where it always was");
    s_pad[1].rt = 0; unplug(1); polls(5);

    /* a controller that refuses */
    unplug(0); polls(5); s_pad[0].refuses = 1; count_anew(); plug(0, SDL_CONTROLLER_TYPE_PS5); polls(200);
    check(s_pad[0].refuses == 1 + PAD_TRIG_TRIES && !s_pad[0].effects, "a controller that refuses is asked three times");
    check(pull(20) && !pull(0), "... and its press point stays");
    s_pad[0].refuses = 0; polls(50);
    check(s_pad[0].effects == 0, "... and it is left alone until it is plugged in again");
    unplug(0); polls(5); plug(0, SDL_CONTROLLER_TYPE_PS5); polls(20);
    check(kinds(0, 5, 0x25), "plugged in again: felt");

    /* the end */
    plug(1, SDL_CONTROLLER_TYPE_XBOXONE); polls(20); count_anew();
    t0 = s_ms;
    check(pad_triggers_off_wait(150) == 1 && s_pad[0].effects == 1 && kinds(0, 5, 5) && !s_pad[1].effects,
          "the end: a loose packet to the controller that felt something, and to no other");
    check(s_ms - t0 == 22, "... and 22 ms for SDL to send it");
    polls(20);
    check(s_pad[0].effects == 1, "... after which nothing more is sent");
    pad_set_trigger_strength(3); polls(20); pad_lock(); t0 = s_ms;
    check(pad_triggers_off_wait(150) == 0 && s_ms - t0 <= 151, "the end while another thread holds the pads: gives up in time");
    pad_unlock();
    pad_set_trigger_strength(3); polls(20); s_pad[0].refuses = 1; t0 = s_ms;
    check(pad_triggers_off_wait(150) == 0 && s_ms - t0 <= 150 && s_pad[0].refuses == 4, "the end with a controller that refuses: three tries");
    s_pad[0].refuses = 0;
    pad_set_trigger_strength(3); polls(20); count_anew(); cellPadEnd();
    check(s_pad[0].effects == 1 && kinds(0, 5, 5), "cellPadEnd lets go before it closes the controller");

    if (fails) return 1;
    puts("test_pad_triggers_poll: ok");
    return 0;
}
