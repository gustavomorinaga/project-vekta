/* cellAudio's sound device (patch 3052, #270): a device that goes away is closed and the default one opened again,
 * and the title's audio events keep their pace meanwhile. Before the patch the device was opened once: after
 * AUDCLNT_E_DEVICE_INVALIDATED (headphones unplugged, a device reset) the game was silent until it was restarted.
 * The real cellAudio.c with its real threads, on a made-up device that plays in real time: SDL2's calls on Linux, the
 * WASAPI interfaces on Windows (tools/wine-host-tests.sh). No sound card is used. */
#ifdef _WIN32
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
static HRESULT fake_CoCreateInstance(REFCLSID c, LPUNKNOWN o, DWORD x, REFIID i, LPVOID* out);
#define CoCreateInstance fake_CoCreateInstance
#endif
#include <pthread.h>
#include "cellAudio.c"   /* -I libs/audio of the patched tree */

#define RATE 48000.0
#define NOTIFY_KEY 0x1234ull

/* ---- what cellAudio.c needs from the rest of the runtime ---- */
uint8_t* vm_base;   /* never touched: the test opens no port */
uint32_t ppu_vm_size, g_ww_lo, g_ww_hi;
int g_resv_store_active;
void ppu_resv_break_store(uint64_t ea) { (void)ea; }
void spu_lockline_lock(void) { }
void spu_lockline_unlock(void) { }
void spu_coh_notify_write(uint32_t addr) { (void)addr; }
void ps3_ww_report_inline(uint32_t addr, uint64_t val, int width) { (void)addr; (void)val; (void)width; }
static volatile int g_events;   /* audio periods sent to the title */
int sys_event_queue_push_by_id(uint32_t q, uint64_t s, uint64_t a, uint64_t b, uint64_t c)
{ (void)q; (void)s; (void)a; (void)b; (void)c; __atomic_add_fetch(&g_events, 1, __ATOMIC_SEQ_CST); return 0; }
uint32_t sys_event_find_queue_by_key(uint64_t key) { return key == NOTIFY_KEY ? 1 : 0; }
uint32_t sys_event_queue_create_direct(uint64_t key, int32_t size) { (void)key; (void)size; return 1; }
int cellAvconfExt_out_channels(void) { return 0; }
void ps3_hle_register_ctx(uint32_t nid, const char* name, void (*fn)(ppu_context*)) { (void)nid; (void)name; (void)fn; }

static double now_s(void)
{
#ifdef _WIN32
    LARGE_INTEGER f, c; QueryPerformanceFrequency(&f); QueryPerformanceCounter(&c);
    return (double)c.QuadPart / (double)f.QuadPart;
#else
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9;
#endif
}
static void sleep_ms(int ms)
{
#ifdef _WIN32
    Sleep(ms);
#else
    usleep((useconds_t)ms * 1000);
#endif
}

/* ---- the made-up devices: each open is a new one, numbered from 1 ---- */
#define MAX_DEV 64
typedef struct { volatile int open, dead, stuck, endpoint; double queued, at; volatile long long frames; } Dev;
static Dev g_dev[MAX_DEV];
static volatile int g_opened, g_tries, g_misuse;
static volatile int g_endpoint = 1;   /* the default output; 0: the PC has none */
static pthread_mutex_t g_m = PTHREAD_MUTEX_INITIALIZER;

static int dev_open(void)
{
    __atomic_add_fetch(&g_tries, 1, __ATOMIC_SEQ_CST);
    if (!g_endpoint || g_opened + 1 >= MAX_DEV) return 0;
    const int n = ++g_opened;
    g_dev[n].endpoint = g_endpoint; g_dev[n].at = now_s(); g_dev[n].open = 1;
    return n;
}
static double dev_queued(int n)   /* frames waiting, as the device plays them */
{
    Dev* const d = &g_dev[n];
    if (!d->open) g_misuse++;
    pthread_mutex_lock(&g_m);
    const double t = now_s();
    if (!d->stuck) { d->queued -= (t - d->at) * RATE; if (d->queued < 0) d->queued = 0; }
    d->at = t;
    const double q = d->queued;
    pthread_mutex_unlock(&g_m);
    return q;
}
static void dev_play(int n, unsigned frames)
{
    dev_queued(n);
    pthread_mutex_lock(&g_m); g_dev[n].queued += frames; g_dev[n].frames += frames; pthread_mutex_unlock(&g_m);
}
static void dev_close(int n) { if (!g_dev[n].open) g_misuse++; g_dev[n].open = 0; }

#ifdef _WIN32
/* one object of each interface per device; the unused methods stay NULL and would crash the test */
typedef struct { IAudioClient c; IAudioRenderClient r; int n; int refs; BYTE buf[4096 * 8]; } FakeClient;
typedef struct { IMMDevice d; int endpoint; } FakeEndpoint;
#define FC(p) ((FakeClient*)(p))
#define FR(p) ((FakeClient*)((char*)(p) - offsetof(FakeClient, r)))
#define FRAMES 2880u
static void fc_put(FakeClient* f) { if (--f->refs == 0) { dev_close(f->n); free(f); } }
static ULONG STDMETHODCALLTYPE c_Release(IAudioClient* t) { fc_put(FC(t)); return 0; }
static HRESULT STDMETHODCALLTYPE c_Initialize(IAudioClient* t, AUDCLNT_SHAREMODE m, DWORD f, REFERENCE_TIME d, REFERENCE_TIME p, const WAVEFORMATEX* w, LPCGUID g)
{ (void)t; (void)m; (void)f; (void)d; (void)p; (void)w; (void)g; return S_OK; }
static HRESULT STDMETHODCALLTYPE c_SetEventHandle(IAudioClient* t, HANDLE h) { (void)t; (void)h; return S_OK; }
static HRESULT STDMETHODCALLTYPE c_GetBufferSize(IAudioClient* t, UINT32* n) { (void)t; *n = FRAMES; return S_OK; }
static HRESULT STDMETHODCALLTYPE c_GetCurrentPadding(IAudioClient* t, UINT32* n)
{ if (g_dev[FC(t)->n].dead) return (HRESULT)0x88890004; *n = (UINT32)dev_queued(FC(t)->n); return S_OK; }
static HRESULT STDMETHODCALLTYPE c_StartStop(IAudioClient* t) { (void)t; return S_OK; }
static HRESULT STDMETHODCALLTYPE c_GetService(IAudioClient* t, REFIID i, void** o) { (void)i; FC(t)->refs++; *o = &FC(t)->r; return S_OK; }
static IAudioClientVtbl c_vt = { .Release = c_Release, .Initialize = c_Initialize, .SetEventHandle = c_SetEventHandle,
    .GetBufferSize = c_GetBufferSize, .GetCurrentPadding = c_GetCurrentPadding, .Start = c_StartStop, .Stop = c_StartStop, .GetService = c_GetService };
static ULONG STDMETHODCALLTYPE r_Release(IAudioRenderClient* t) { fc_put(FR(t)); return 0; }
static HRESULT STDMETHODCALLTYPE r_GetBuffer(IAudioRenderClient* t, UINT32 n, BYTE** b)
{ if (g_dev[FR(t)->n].dead || n > FRAMES) return (HRESULT)0x88890004; *b = FR(t)->buf; return S_OK; }
static HRESULT STDMETHODCALLTYPE r_ReleaseBuffer(IAudioRenderClient* t, UINT32 n, DWORD f) { (void)f; dev_play(FR(t)->n, n); return S_OK; }
static IAudioRenderClientVtbl r_vt = { .Release = r_Release, .GetBuffer = r_GetBuffer, .ReleaseBuffer = r_ReleaseBuffer };
static ULONG STDMETHODCALLTYPE d_Release(IMMDevice* t) { free(t); return 0; }
static HRESULT STDMETHODCALLTYPE d_Activate(IMMDevice* t, REFIID i, DWORD x, PROPVARIANT* p, void** o)
{
    (void)t; (void)i; (void)x; (void)p;
    const int n = dev_open();
    if (!n) return (HRESULT)0x88890004;
    FakeClient* f = calloc(1, sizeof *f);
    f->c.lpVtbl = &c_vt; f->r.lpVtbl = &r_vt; f->n = n; f->refs = 1; *o = &f->c;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE d_GetId(IMMDevice* t, LPWSTR* id)
{ *id = CoTaskMemAlloc(32); wsprintfW(*id, L"endpoint-%d", ((FakeEndpoint*)t)->endpoint); return S_OK; }
static IMMDeviceVtbl d_vt = { .Release = d_Release, .Activate = d_Activate, .GetId = d_GetId };
static ULONG STDMETHODCALLTYPE e_Release(IMMDeviceEnumerator* t) { (void)t; return 0; }
static HRESULT STDMETHODCALLTYPE e_GetDefault(IMMDeviceEnumerator* t, EDataFlow f, ERole r, IMMDevice** o)
{
    (void)t; (void)f; (void)r;
    if (!g_endpoint) { g_tries++; return (HRESULT)0x80070490; }
    FakeEndpoint* e = calloc(1, sizeof *e); e->d.lpVtbl = &d_vt; e->endpoint = g_endpoint; *o = &e->d;
    return S_OK;
}
static IMMDeviceEnumeratorVtbl e_vt = { .Release = e_Release, .GetDefaultAudioEndpoint = e_GetDefault };
static IMMDeviceEnumerator g_enum = { &e_vt };
static HRESULT fake_CoCreateInstance(REFCLSID c, LPUNKNOWN o, DWORD x, REFIID i, LPVOID* out)
{ (void)c; (void)o; (void)x; (void)i; *out = &g_enum; return S_OK; }
#else
Uint32 SDL_WasInit(Uint32 f) { return f; }
int SDL_InitSubSystem(Uint32 f) { (void)f; return 0; }
void SDL_QuitSubSystem(Uint32 f) { (void)f; }
const char* SDL_GetCurrentAudioDriver(void) { return "fake"; }
SDL_bool SDL_SetHint(const char* n, const char* v) { (void)n; (void)v; return SDL_TRUE; }
const char* SDL_GetError(void) { return "no such device"; }
void SDL_Delay(Uint32 ms) { usleep(ms * 1000); }
SDL_AudioDeviceID SDL_OpenAudioDevice(const char* n, int c, const SDL_AudioSpec* w, SDL_AudioSpec* h, int a)
{ (void)n; (void)c; (void)a; *h = *w; return (SDL_AudioDeviceID)dev_open(); }
void SDL_CloseAudioDevice(SDL_AudioDeviceID n) { dev_close((int)n); }
void SDL_PauseAudioDevice(SDL_AudioDeviceID n, int p) { (void)n; (void)p; }
int SDL_QueueAudio(SDL_AudioDeviceID n, const void* p, Uint32 len) { (void)p; dev_play((int)n, len / 8); return 0; }
/* as SDL 2: a device that is gone goes on eating its queue, and only the status tells */
Uint32 SDL_GetQueuedAudioSize(SDL_AudioDeviceID n) { return (Uint32)dev_queued((int)n) * 8; }
SDL_AudioStatus SDL_GetAudioDeviceStatus(SDL_AudioDeviceID n) { return g_dev[n].dead ? SDL_AUDIO_STOPPED : SDL_AUDIO_PLAYING; }
#endif

static int g_fail;
static void check(int ok, const char* what) { printf("%s %s\n", ok ? "ok  " : "FAIL", what); fflush(stdout); g_fail += !ok; }
/* the title's audio periods per second over ms (the PS3's: 187.5) */
static double pace(int ms)
{
    const int e = g_events; const double t = now_s();
    sleep_ms(ms);
    return (g_events - e) / (now_s() - t);
}
static int paced(double r) { if (r < 165 || r > 215) printf("     %.1f periods/s\n", r); return r >= 165 && r <= 215; }
/* wait until device n is open and has been given sound by the mix for a while */
static int plays(int n, int ms)
{
    for (; ms > 0; ms -= 20) {
        if (g_opened >= n && g_dev[n].open && g_dev[n].frames > 48000 / 4) return 1;
        sleep_ms(20);
    }
    return 0;
}
static int open_now(void) { int k = 0; for (int i = 1; i < MAX_DEV; i++) k += g_dev[i].open; return k; }

int main(void)
{
    if (cellAudioInit() != CELL_OK) { puts("FAIL cellAudioInit"); return 1; }
    cellAudioSetNotifyEventQueue(NOTIFY_KEY);
    check(plays(1, 3000), "the first device plays");
    check(paced(pace(1000)), "real-time pace on it");

    /* the device goes and there is no other */
    g_endpoint = 0; g_dev[1].dead = 1;
    sleep_ms(100);
    const int tries = g_tries;
    check(paced(pace(1500)), "real-time pace with no device");
    check(g_tries > tries, "it keeps looking for one");
    check(g_tries - tries < 10, "not in a tight loop");
    check(!g_dev[1].open, "the lost device is closed");

    /* one comes back */
    g_endpoint = 1;
    check(plays(2, 8000), "the sound comes back by itself");
    if (g_fail) { puts("test_audio_device: FAILED"); return 1; }
    check(paced(pace(1000)), "real-time pace on the new device");

    /* it dies without a word: it only stops taking sound */
    g_dev[2].stuck = 1;
    sleep_ms(300);
    check(paced(pace(1200)), "real-time pace while a device takes no sound");
    check(plays(3, 12000), "a device that stops taking sound is replaced");
    check(!g_dev[2].open, "and closed");
    check(paced(pace(1000)), "real-time pace after it");

#ifdef _WIN32
    /* another default output (headphones plugged in), the old one still there */
    g_endpoint = 2;
    check(plays(4, 9000) && g_dev[4].endpoint == 2, "the sound moves to the new default device");
    sleep_ms(300);
    check(!g_dev[3].open, "and leaves the old one");
#endif
    const int last = g_opened;
    sleep_ms(1500);
    check(g_opened == last, "a good device is left alone");

    cellAudioQuit();
    check(open_now() == 0, "Quit closes every device");
    check(g_misuse == 0, "no device is used after it is closed");
    puts(g_fail ? "test_audio_device: FAILED" : "test_audio_device: ok");
    return g_fail != 0;
}
