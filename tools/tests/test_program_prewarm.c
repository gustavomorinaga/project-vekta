/* Programs translated before their first draw (patch 2127), engine side: rsx_draw_engine.c and rsx_prewarm.h driven
 * against the stub backend of ps3recomp's own test_rsx_draw_engine.c, with a translate entry that records what it is
 * given. No GPU, no translator. test_program_prewarm.sh builds and runs it, once per argument:
 *   (none)  the texts, the order, the bound, the hold, the log line's counts
 *   off     PS3RECOMP_VK_PREWARM=0: nothing is queued, nothing is translated
 *   exit    exit() with a translation running and more queued: ends after that one, without a crash */
#ifdef _WIN32   /* MinGW has neither */
#define setenv(n, v, o) _putenv_s(n, v)
#define unsetenv(n) _putenv_s(n, "")
#endif
#define main old_engine_tests_main
#include "test_rsx_draw_engine.c"
#undef main
#include "rsx_fp_decompiler.h"
#include "rsx_prewarm.h"
#include <time.h>

static void ms(int n) { const struct timespec t = { n / 1000, (n % 1000) * 1000000L }; nanosleep(&t, NULL); }

/* ---- the backend: pipeline_create keeps the draw's two texts, program_translate the worker's */
#define MAX_MADE 64
static char* g_draw[2];
static struct { char* text; int fragment; } g_made[MAX_MADE];
static uint64_t g_create_end, g_next_start;   /* a draw's pipeline_create, and the first translation after it */
static int g_n_made, g_n_started, g_slow_ms, g_in_create_ms, g_started_in_create = -1;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;

static int made(void) { return __atomic_load_n(&g_n_made, __ATOMIC_ACQUIRE); }
static int started(void) { return __atomic_load_n(&g_n_started, __ATOMIC_ACQUIRE); }
static int wait_made(int n) { for (int i = 0; i < 500 && made() < n; i++) ms(10); return made() == n; }

static int stub_translate(void* u, const char* hlsl, int fragment)
{
    (void)u;
    if (__atomic_load_n(&g_create_end, __ATOMIC_ACQUIRE) && !g_next_start) g_next_start = rsx_prewarm_now();
    __atomic_fetch_add(&g_n_started, 1, __ATOMIC_ACQ_REL);
    if (g_slow_ms) ms(g_slow_ms);
    pthread_mutex_lock(&g_mu);
    if (g_n_made < MAX_MADE) {
        g_made[g_n_made].text = strdup(hlsl);
        g_made[g_n_made].fragment = fragment;
        __atomic_fetch_add(&g_n_made, 1, __ATOMIC_ACQ_REL);
    }
    pthread_mutex_unlock(&g_mu);
    return 1;
}
static u32 keeping_create(void* u, const char* vs, const char* ps, const rsx_be_render_state* rs,
                          const rsx_vertex_layout_plan* layout, u32 stride, rsx_be_format rt, u32 rt_count)
{
    free(g_draw[0]); free(g_draw[1]);
    g_draw[0] = strdup(vs); g_draw[1] = strdup(ps);
    if (g_in_create_ms) {
        ms(10);                     /* one taken just before the hold has started by now */
        const int before = started();
        ms(g_in_create_ms);
        g_started_in_create = started() - before;
        __atomic_store_n(&g_create_end, rsx_prewarm_now(), __ATOMIC_RELEASE);
    }
    return stub_pipeline_create(u, vs, ps, rs, layout, stride, rt, rt_count);
}
static int made_has(const char* text, int fragment)
{
    for (int i = 0; i < made(); i++)
        if (g_made[i].fragment == fragment && !strcmp(g_made[i].text, text)) return 1;
    return 0;
}

/* ---- programs, as a title's file holds them */
static void vp_file(u8* be, u32 swz)              /* MOV o0,v0.swz ; MOV o1,v3 ; END, big-endian words */
{
    u8 le[32];
    rsx_test_vp_mov_out(le, 0, swz, 0, 0);
    rsx_test_vp_mov_out(le + 16, 3, RSX_TEST_VP_SWZ_IDENT, 1, 1);
    for (u32 i = 0; i < 32; i++) be[i] = le[i ^ 3u];
}
static void vp_upload(const u8* be)               /* as SET_TRANSFORM_PROGRAM delivers them */
{
    m(0x1E9C, 0);
    for (u32 i = 0; i < 32; i += 4)
        m(0xB80 + i % 32, (u32)be[i] << 24 | (u32)be[i + 1] << 16 | (u32)be[i + 2] << 8 | be[i + 3]);
    m(0x1EA0, 0);
}
/* TEX r0,TC0 ; MUL r0,r0,{constant} ; END: a unit sampled and an inline constant */
static u32 fp_file(u8* p, float constant)
{
    rsx_test_fp_instr(p, RSX_TEST_FP_OPC(RSX_TEST_FP_OP_TEX) | RSX_TEST_FP_MASK_XYZW | RSX_TEST_FP_INSRC_TC0,
                      RSX_TEST_FP_SRC_INPUT | RSX_TEST_FP_SWZ_IDENT);
    rsx_test_fp_instr(p + 16, RSX_TEST_FP_OPC(0x02) | RSX_TEST_FP_MASK_XYZW | RSX_TEST_FP_END, RSX_TEST_FP_SWZ_IDENT);
    rsx_test_fp_put_word(p + 24, 2u | RSX_TEST_FP_SWZ_IDENT);       /* src1: the constant after it */
    for (int i = 0; i < 4; i++) { u32 w; memcpy(&w, &constant, 4); rsx_test_fp_put_word(p + 32 + 4 * i, w); }
    return 48;
}

static rsx_draw_backend backend(void)
{
    rsx_draw_backend be = g_stub_backend;
    be.pipeline_create = keeping_create;
    be.program_translate = stub_translate;
    return be;
}

/* ---- the queue alone */
static int g_order[8], g_n_order;
static uint32_t g_ends, g_end_dropped;
static void order_work(void* u, uint32_t kind, uint8_t* b, uint32_t n)
{ (void)u; (void)b; (void)n; if (g_n_order < 8) g_order[g_n_order] = (int)kind; __atomic_fetch_add(&g_n_order, 1, __ATOMIC_ACQ_REL); }
static void order_end(void* u, uint32_t dropped)
{ (void)u; g_end_dropped += dropped; __atomic_fetch_add(&g_ends, 1u, __ATOMIC_ACQ_REL); }

static void test_queue(void)
{
    printf("-- the queue\n");
    static rsx_prewarm q = RSX_PREWARM_INIT;
    q.work = order_work; q.batch_end = order_end; q.quiet_ns = 100000000ull;
    static u8 big[1u << 20];
    for (int i = 0; i < 20; i++) rsx_prewarm_push(&q, (uint32_t)i, big, sizeof big);
    CHECK(q.bytes <= RSX_PREWARM_BYTES && q.newest->kind == 19 && q.oldest->kind == 13,
          "20 MB handed over, at most %u bytes kept, the oldest dropped (%u bytes, %u..%u)", RSX_PREWARM_BYTES,
          q.bytes, q.oldest->kind, q.newest->kind);
    CHECK(rsx_prewarm_start(&q) == 0, "the thread starts");
    for (int i = 0; i < 200 && __atomic_load_n(&g_ends, __ATOMIC_ACQUIRE) < 1; i++) ms(10);
    CHECK(g_n_order == 7 && g_order[0] == 19 && g_order[1] == 18 && g_order[6] == 13, "newest first (%d: %d %d .. %d)",
          g_n_order, g_order[0], g_order[1], g_order[6]);
    CHECK(g_ends == 1 && g_end_dropped == 13, "one batch, its drops counted (%u, %u)", g_ends, g_end_dropped);
    rsx_prewarm_stop(&q);
    CHECK(!q.running && !q.newest && g_ends == 1, "stopped, and an ended batch is not ended twice");
}

/* the worker's own priority, read by its work before and after 200 ms */
static int g_prio[2] = { 99, 99 };
static int prio(void)
{
#ifdef _WIN32
    return GetThreadPriority(GetCurrentThread());
#elif defined(__linux__)
    return -getpriority(PRIO_PROCESS, (id_t)syscall(SYS_gettid));
#else
    return -1;
#endif
}
static void prio_work(void* u, uint32_t kind, uint8_t* b, uint32_t n)
{ (void)u; (void)kind; (void)b; (void)n; g_prio[0] = prio(); __atomic_fetch_add(&g_n_order, 1, __ATOMIC_ACQ_REL); ms(200); g_prio[1] = prio(); }
static void test_priority(void)
{
    printf("-- the priority\n");
    static rsx_prewarm q = RSX_PREWARM_INIT;
    q.work = prio_work; q.batch_end = order_end; q.quiet_ns = 100000000ull;
    g_n_order = 0;
    CHECK(rsx_prewarm_start(&q) == 0, "the thread starts");
    rsx_prewarm_push(&q, 0, "x", 1);
    for (int i = 0; i < 200 && !__atomic_load_n(&g_n_order, __ATOMIC_ACQUIRE); i++) ms(5);
    rsx_prewarm_hold(&q, 1);                      /* a draw comes while the program is being translated */
    rsx_prewarm_stop(&q);
    CHECK(g_prio[0] < 0, "a translation runs below the title's threads (%d)", g_prio[0]);
#ifdef _WIN32
    CHECK(g_prio[1] == THREAD_PRIORITY_NORMAL, "and at their priority once a draw waits (%d)", g_prio[1]);
#endif
}

static void test_texts(void)
{
    printf("-- the worker's texts are the draw's\n");
    const rsx_draw_backend be = backend();
    u8 vp[32], fp[48];
    vp_file(vp, RSX_TEST_VP_SWZ(2, 0, 1, 3));
    const u32 n = fp_file(fp, 0.25f);
    rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, sizeof vp);   /* before the backend is up: kept until it is */
    engine_up_with(&be);
    rsx_prewarm_program(RSX_PREWARM_FRAGMENT, fp, n);
    CHECK(wait_made(2), "both programs are handed to the backend (%d)", made());
    rsx_prewarm_program(RSX_PREWARM_FRAGMENT, fp, n);
    rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, sizeof vp);
    rsx_prewarm_program(RSX_PREWARM_VERTEX + 7, vp, sizeof vp);
    rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, 8);
    ms(100);
    CHECK(made() == 2, "a program seen before, an unknown kind and a stub of one are not (%d)", made());

    /* the draw: the program in guest memory with its constant patched since, a texture bound */
    fp_file(vm_base + TEX_OFFSET, 0.75f);
    m(0x8E4, TEX_OFFSET | 2);
    m(0x1D60, 0x02000440u);                       /* SHADER_CONTROL: 32-bit exports, and bits no text depends on */
    vp_upload(vp);
    bind_texture_unit(RSX_LOCATION_MAIN, 0x50000u);
    draw_triangle();
    CHECK(stub.n_draw == 1 && g_draw[0], "a draw with the two programs");
    CHECK(strstr(g_draw[0], "ATTR3") && !strstr(g_draw[0], "ATTR1;"), "its vertex text is the compact one");
    CHECK(made_has(g_draw[0], 0), "its vertex text was translated ahead");
    CHECK(made_has(g_draw[1], 1), "its fragment text was translated ahead");

    /* a state the guess does not have: another text, drawn all the same */
    m(0x0304, 1); m(0x0308, 0x0204);              /* alpha test, GREATER */
    draw_triangle();
    CHECK(stub.n_draw == 2 && stub.n_pipeline_create == 2, "an alpha-tested draw draws (%d, %d)", stub.n_draw,
          stub.n_pipeline_create);
    CHECK(made_has(g_draw[0], 0) && !made_has(g_draw[1], 1), "its vertex text is ready, its fragment text is a miss");
    m(0x0304, 0);

    /* the line's counts: a text counts at its first draw only */
    rsx_prewarm_drawn(11, 1); rsx_prewarm_drawn(12, 0); rsx_prewarm_drawn(11, 1); rsx_prewarm_drawn(13, 1);
    engine_down();
    CHECK(made() == 2, "nothing is translated after the shutdown");
}

static void test_hold(void)
{
    printf("-- the draw comes first\n");
    const rsx_draw_backend be = backend();
    engine_up_with(&be);
    const int base = made();
    u8 vp[32];
    fp_file(vm_base + TEX_OFFSET, 0.5f);
    m(0x8E4, TEX_OFFSET | 2);
    m(0x1D60, 0x40);
    vp_file(vp, RSX_TEST_VP_SWZ(3, 3, 3, 3));
    vp_upload(vp);
    g_slow_ms = 50;
    for (u32 i = 0; i < 8; i++) { vp_file(vp, RSX_TEST_VP_SWZ(i & 3u, i >> 2, 1, 2)); rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, 32); }
    ms(120);
    g_in_create_ms = 200;
    draw_triangle();
    g_in_create_ms = 0;
    CHECK(g_started_in_create == 0, "no translation starts while a draw makes its pipeline (%d)", g_started_in_create);
    CHECK(made() < base + 8, "with programs still waiting (%d of 8)", made() - base);
    CHECK(wait_made(base + 8), "and they are translated after it (%d of 8)", made() - base);
    CHECK(g_next_start >= g_create_end + RSX_PREWARM_REST_NS, "not before a rest: first draws come in bursts (%d ms)",
          (int)((int64_t)(g_next_start - g_create_end) / 1000000));

    g_slow_ms = 300;
    vp_file(vp, RSX_TEST_VP_SWZ(0, 0, 0, 1)); rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, 32);
    vp_file(vp, RSX_TEST_VP_SWZ(0, 0, 0, 2)); rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, 32);
    const int s0 = started();
    ms(100);
    engine_down();
    const int after = started();
    ms(400);
    CHECK(after <= s0 + 1 && started() == after, "a shutdown waits for the running translation only (%d, %d)",
          after - s0, started() - after);
    g_slow_ms = 0;
}

int main(int argc, char** argv)
{
    vm_base = calloc(1, GUEST_BYTES);
    if (!vm_base) return 2;
    ppu_vm_size = GUEST_BYTES;
    const rsx_draw_backend be = backend();
    u8 vp[32];
    if (argc > 1 && !strcmp(argv[1], "off")) {
        setenv("PS3RECOMP_VK_PREWARM", "0", 1);
        engine_up_with(&be);
        vp_file(vp, RSX_TEST_VP_SWZ_IDENT);
        rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, sizeof vp);
        ms(200);
        CHECK(started() == 0, "PS3RECOMP_VK_PREWARM=0 translates nothing ahead (%d)", started());
        engine_down();
    } else if (argc > 1 && !strcmp(argv[1], "exit")) {
        engine_up_with(&be);
        g_slow_ms = 300;
        for (u32 i = 0; i < 64; i++) { vp_file(vp, RSX_TEST_VP_SWZ(i & 3u, i >> 2 & 3u, i >> 4, 0)); rsx_prewarm_program(RSX_PREWARM_VERTEX, vp, 32); }
        ms(100);
        exit(0);   /* the shell gives it 5 s: 64 translations take 19 */
    } else {
        test_queue();
        test_priority();
        test_texts();
        test_hold();
    }
    printf("program prewarm failures: %d\n", g_failures);
    return g_failures ? 1 : 0;
}
