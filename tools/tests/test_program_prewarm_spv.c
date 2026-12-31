/* Programs translated before their first draw (patch 2127), the Vulkan backend's side. backend_cut.h holds the
 * backend's own vk_cache_dir, vk_cache_write, vk_spv_path, vk_spv_read, vk_eng_program_translate (the prewarm
 * thread's) and vk_eng_translate (the draw's), cut out of rsx_vulkan_backend.c by test_program_prewarm.sh; Vulkan and
 * the translator are stand-ins. The one
 * argument is an empty folder, or 0 for the run with the caches off. */
#include "rsx_shader_spirv.h"
#include "rsx_vk_cache_key.h"
#include "rsx_vk_disk_cache.h"
#include <pthread.h>
#include <signal.h>
#include <sys/resource.h>
#include <unistd.h>

static int g_bad;
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); g_bad = 1; } } while (0)

/* what the cut functions use of the backend */
#define VK_CACHE_VERSION 2u
#define VK_SPV_WORDS (256u * 1024u)
#define VK_LOG(...) fprintf(stderr, __VA_ARGS__)
#define PS3_TRACE_BEGIN(v) const int v = 0
#define PS3_TRACE_END(v, name, arg) ((void)(v))
typedef int VkShaderModule;
typedef struct { int sType; size_t codeSize; const u32* pCode; } VkShaderModuleCreateInfo;
enum { VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, VK_SUCCESS = 0 };
static struct { int device; } s_vk;
static struct { u32* spv; char log[256]; } s_g;
static u32 g_module_words, g_module_last;
static int pvkCreateShaderModule(int d, const VkShaderModuleCreateInfo* ci, const void* a, VkShaderModule* out)
{ (void)d; (void)a; g_module_words = (u32)(ci->codeSize / 4); g_module_last = ci->pCode[g_module_words - 1]; *out = 1; return 0; }
static int g_first, g_ready;
void rsx_prewarm_drawn(u64 key, int ready) { (void)key; g_first++; g_ready += ready; }

/* the translator: one at a time and remembered, as the real one; the words follow from the text */
static pthread_mutex_t g_tr = PTHREAD_MUTEX_INITIALIZER;
static char g_known[256][32];
static int g_n_known, g_runs;
#define WORDS 20000u
int rsx_hlsl_to_spirv_available(void) { return 1; }
unsigned long long rsx_hlsl_to_spirv_id(void) { return 0x1234u; }
static u32 last_word(const char* hlsl) { u32 h = 5381; while (*hlsl) h = h * 33u + (unsigned char)*hlsl++; return h; }
int rsx_hlsl_to_spirv(const char* hlsl, int stage, u32* words, u32 max_words, u32* n, char* log, u32 log_size)
{
    (void)stage; (void)max_words;
    *n = 0;
    if (!strcmp(hlsl, "bad")) { snprintf(log, log_size, "bad"); return -1; }
    pthread_mutex_lock(&g_tr);
    int i = 0;
    while (i < g_n_known && strcmp(g_known[i], hlsl)) i++;
    if (i == g_n_known) { snprintf(g_known[g_n_known++ % 256], sizeof g_known[0], "%s", hlsl); g_runs++; usleep(500); }
    for (u32 k = 0; k < WORDS; k++) words[k] = last_word(hlsl);
    words[0] = 0x07230203u;
    pthread_mutex_unlock(&g_tr);
    *n = WORDS;
    return 0;
}
#include "backend_cut.h"

static pthread_barrier_t g_gate;
static void* worker(void* p)
{
    (void)p;
    for (int i = 0; i < 100; i++) {
        char text[32];
        snprintf(text, sizeof text, "both %d", i);
        pthread_barrier_wait(&g_gate);
        CHECK(vk_eng_program_translate(NULL, text, 1) >= 0);
    }
    CHECK(strcmp(s_vk_cache_tmp, ".tmp"));   /* not the draw's temporary file, or one renames what the other writes */
    return NULL;
}
/* one program on a prewarm thread of its own */
struct ask { const char* text; int fragment, r; };
static void* ahead_main(void* p) { struct ask* a = p; a->r = vk_eng_program_translate(NULL, a->text, a->fragment); return NULL; }
static int ahead(const char* text, int fragment)
{
    struct ask a = { text, fragment, -2 };
    pthread_t th;
    pthread_create(&th, NULL, ahead_main, &a);
    pthread_join(th, NULL);
    return a.r;
}
static int files(const char* dir, const char* end)
{
    int n = 0;
    DIR* d = opendir(dir);
    for (struct dirent* e; (e = readdir(d));) {
        const size_t l = strlen(e->d_name), k = strlen(end);
        n += l > k && !strcmp(e->d_name + l - k, end);
    }
    closedir(d);
    return n;
}
static int draw(const char* text, int fragment)   /* 1: the module is whole and is this text's */
{
    VkShaderModule m = 0;
    u64 h = 0;
    g_module_words = 0;
    return vk_eng_translate(text, fragment ? RSX_SHADER_STAGE_FRAGMENT : RSX_SHADER_STAGE_VERTEX, &m, &h) == 0 &&
           g_module_words == WORDS && g_module_last == last_word(text);
}

int main(int argc, char** argv)
{
    if (argc != 2) return 2;
    const char* dir = argv[1];
    s_g.spv = malloc(VK_SPV_WORDS * 4u);
    if (!strcmp(dir, "0")) {                          /* the caches off: nothing is made ahead */
        setenv("PS3RECOMP_VK_CACHE", "0", 1);
        CHECK(ahead("off", 0) == 0 && g_runs == 0);
        CHECK(draw("off", 0) && g_runs == 1 && g_first == 0);
        return g_bad;
    }
    setenv("PS3RECOMP_VK_CACHE", dir, 1);
    { char p[600]; vk_spv_path("", RSX_SHADER_STAGE_VERTEX, p, sizeof p); }

    /* made ahead, found by the draw; a second time there is nothing to do; the stage is part of the name */
    CHECK(ahead("one", 0) == 1 && files(dir, ".spv") == 1);
    CHECK(ahead("one", 0) == 0);
    CHECK(draw("one", 0) && g_first == 1 && g_ready == 1 && g_runs == 1);
    CHECK(draw("two", 0) && g_first == 2 && g_ready == 1);
    CHECK(ahead("bad", 0) == -1 && files(dir, ".spv") == 2);

    /* a file cut short by a power cut is made again, by whoever comes first */
    { char p[600]; vk_spv_path("one", RSX_SHADER_STAGE_VERTEX, p, sizeof p); FILE* f = fopen(p, "wb"); fclose(f); }
    CHECK(ahead("one", 0) == 1 && draw("one", 0));

    /* the draw and the worker ask for the same program at the same moment, 100 times */
    pthread_t th;
    pthread_barrier_init(&g_gate, NULL, 2);
    pthread_create(&th, NULL, worker, NULL);
    for (int i = 0; i < 100; i++) {
        char text[32];
        snprintf(text, sizeof text, "both %d", i);
        pthread_barrier_wait(&g_gate);
        CHECK(draw(text, 1));
    }
    pthread_join(th, NULL);
    CHECK(!strcmp(s_vk_cache_tmp, ".tmp"));
    CHECK(files(dir, ".spv") == 102 && files(dir, ".tmp") == 0);
    for (int i = 0; i < 100; i++) {
        char text[32], p[600];
        snprintf(text, sizeof text, "both %d", i);
        vk_spv_path(text, RSX_SHADER_STAGE_FRAGMENT, p, sizeof p);
        CHECK(vk_spv_read(p, s_g.spv) == WORDS && s_g.spv[WORDS - 1] == last_word(text));
    }

    /* a full disk (a file may not grow past 4 KB): no file and no leftover, and the draw has its program from the
     * translator's memory */
    struct rlimit was, small;
    getrlimit(RLIMIT_FSIZE, &was);
    small = was; small.rlim_cur = 4096;
    signal(SIGXFSZ, SIG_IGN);
    setrlimit(RLIMIT_FSIZE, &small);
    int runs = g_runs;
    CHECK(ahead("full", 0) == 1 && files(dir, ".spv") == 102 && files(dir, ".tmp") == 0);
    CHECK(draw("full", 0) && g_runs == runs + 1);
    setrlimit(RLIMIT_FSIZE, &was);

    /* a folder that takes no new file: moved away, as root may write into a read-only one */
    char away[600];
    snprintf(away, sizeof away, "%s.away", dir);
    CHECK(rename(dir, away) == 0);
    runs = g_runs;
    CHECK(ahead("nowhere", 0) == 1 && draw("nowhere", 0) && g_runs == runs + 1);
    CHECK(rename(away, dir) == 0 && files(dir, ".spv") == 102);

    if (!g_bad) printf("test_program_prewarm_spv: ok\n");
    return g_bad;
}
