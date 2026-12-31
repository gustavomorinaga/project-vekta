/* cellAudio's fold of an 8-channel port into stereo (patch 3054): each channel's weight on the left and the right.
 * Killzone HD plays every level's ambient sound on channels 4 and 5 alone, so their weight is how loud it is beside
 * the rest. Before the patch it was 0.5, 3 dB below the usual 0.707. The real cellAudio.c; no sound device is opened. */
#include "cellAudio.c"   /* -I libs/audio of the patched tree */

/* ---- what cellAudio.c needs from the rest of the runtime; the test never gets there ---- */
uint8_t* vm_base;
uint32_t ppu_vm_size, g_ww_lo, g_ww_hi;
int g_resv_store_active;
void ppu_resv_break_store(uint64_t ea) { (void)ea; }
void spu_lockline_lock(void) { }
void spu_lockline_unlock(void) { }
void spu_coh_notify_write(uint32_t addr) { (void)addr; }
void ps3_ww_report_inline(uint32_t addr, uint64_t val, int width) { (void)addr; (void)val; (void)width; }
int sys_event_queue_push_by_id(uint32_t q, uint64_t s, uint64_t a, uint64_t b, uint64_t c)
{ (void)q; (void)s; (void)a; (void)b; (void)c; return 0; }
uint32_t sys_event_find_queue_by_key(uint64_t key) { (void)key; return 0; }
uint32_t sys_event_queue_create_direct(uint64_t key, int32_t size) { (void)key; (void)size; return 0; }
int cellAvconfExt_out_channels(void) { return 0; }
void ps3_hle_register_ctx(uint32_t nid, const char* name, void (*fn)(ppu_context*)) { (void)nid; (void)name; (void)fn; }
Uint32 SDL_WasInit(Uint32 f) { return f; }
int SDL_InitSubSystem(Uint32 f) { (void)f; return -1; }
void SDL_QuitSubSystem(Uint32 f) { (void)f; }
const char* SDL_GetCurrentAudioDriver(void) { return "none"; }
SDL_bool SDL_SetHint(const char* n, const char* v) { (void)n; (void)v; return SDL_TRUE; }
const char* SDL_GetError(void) { return "no device"; }
void SDL_Delay(Uint32 ms) { (void)ms; }
SDL_AudioDeviceID SDL_OpenAudioDevice(const char* n, int c, const SDL_AudioSpec* w, SDL_AudioSpec* h, int a)
{ (void)n; (void)c; (void)w; (void)h; (void)a; return 0; }
void SDL_CloseAudioDevice(SDL_AudioDeviceID n) { (void)n; }
void SDL_PauseAudioDevice(SDL_AudioDeviceID n, int p) { (void)n; (void)p; }
int SDL_QueueAudio(SDL_AudioDeviceID n, const void* p, Uint32 len) { (void)n; (void)p; (void)len; return 0; }
Uint32 SDL_GetQueuedAudioSize(SDL_AudioDeviceID n) { (void)n; return 0; }
SDL_AudioStatus SDL_GetAudioDeviceStatus(SDL_AudioDeviceID n) { (void)n; return SDL_AUDIO_STOPPED; }

int main(void)
{
    static const struct { int ch; float left, right; } want[] = {
        { 0, 1.0f, 0.0f }, { 1, 0.0f, 1.0f },         /* front */
        { 2, 0.707f, 0.707f },                        /* centre */
        { 4, 0.707f, 0.0f }, { 5, 0.0f, 0.707f },     /* the surround pair */
    };
    static float buf[8 * CELL_AUDIO_BLOCK_SAMPLES * 8];
    static const uint8_t one_be[4] = { 0x3F, 0x80, 0, 0 };   /* 1.0f as the game writes it */
    int fail = 0;

    mutex_init(&s_audio_mutex);
    AudioPortSlot* const port = &s_ports[0];
    port->in_use = port->running = 1;
    port->param.nChannel = 8; port->param.nBlock = 8; port->param.level = 1.0f;
    port->buffer = buf;

    for (size_t i = 0; i < sizeof want / sizeof want[0]; i++) {
        float* const block = buf + (port->read_index % 8) * CELL_AUDIO_BLOCK_SAMPLES * 8;
        for (int s = 0; s < CELL_AUDIO_BLOCK_SAMPLES; s++) memcpy(&block[s * 8 + want[i].ch], one_be, 4);
        audio_mix_one_block();
        int bad = 0;
        for (int s = 0; s < CELL_AUDIO_BLOCK_SAMPLES; s++)
            bad += fabsf(s_mix_buffer[s * 2] - want[i].left) > 1e-4f || fabsf(s_mix_buffer[s * 2 + 1] - want[i].right) > 1e-4f;
        printf("%s channel %d: left %.3f, right %.3f (expected %.3f, %.3f)\n", bad ? "FAIL" : "ok  ", want[i].ch,
               s_mix_buffer[0], s_mix_buffer[1], want[i].left, want[i].right);
        fail += bad != 0;
    }
    puts(fail ? "test_audio_fold: FAILED" : "test_audio_fold: ok");
    return fail != 0;
}
