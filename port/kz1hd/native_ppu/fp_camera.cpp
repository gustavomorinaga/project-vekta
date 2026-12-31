/*
 * FirstPerson_CameraStep func_001FD9C0(fp r3, dt f1), wrapped. See native_ppu.h.
 *
 * It builds the first-person view fp+0x1E0 (camera to world, 4x4 f32, row vectors, translation in the last row) and
 * the matrix the arms and weapon are drawn with, fp+0xA0 (body position x body heading x the view pitch about the
 * camera bone), from the arms pose of this frame (palette at *(fp+0x0C)+0x74, 0x40 a bone); then it shakes the view
 * alone (re-kb note 31; the shake lists fp+0x2BC and fp+0x2C8, amplitude fp+0x2D4). The body is the lifted one.
 *
 * KZ_FPW_LOG=<file> (default off): one line a frame with the arms' root bone (bone 0) and the camera bone (fp+0x44)
 * in the view's own frame (the weapon's place on the screen, before the projection), the ticks of the game clock
 * this frame (clock object *0x828734, +0x68), dt, the shake amplitude and the view's position, to tell uneven steps
 * from smooth motion (tools/fpw_steps.py reads it); and over every bone of the palette the largest step, the largest
 * second difference (jerk) and that bone; then the weapon lag fp+0x2A8/+0x2AC, the view yaw and pitch fp+0x148/+0x14C,
 * the body heading and the sway fp+0x170/+0x174.
 *
 * View Shake, Camera Bob and Weapon Sway (view_calm.h) act here too, below their defaults only: the lifted body runs
 * with smaller inputs, which are put back after it.
 */
#include "native_ppu.h"
#include "../view_calm.h"
#include <stdio.h>
#include <stdlib.h>

namespace {

struct M4 { double m[4][4]; };

M4 rdm(uint32_t ea)
{
    M4 r;
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 4; j++) r.m[i][j] = ldf(ea + 16u * i + 4u * j);
    return r;
}

/* the point p (row vector, w = 1) through a */
void xf(const M4& a, const double p[3], double o[3])
{
    for (int j = 0; j < 3; j++) o[j] = p[0] * a.m[0][j] + p[1] * a.m[1][j] + p[2] * a.m[2][j] + a.m[3][j];
}

/* a world point in the view's frame: the view's rows are its axes (orthonormal), its last row its place */
void to_view(const M4& v, const double w[3], double o[3])
{
    const double d[3] = {w[0] - v.m[3][0], w[1] - v.m[3][1], w[2] - v.m[3][2]};
    for (int i = 0; i < 3; i++) o[i] = d[0] * v.m[i][0] + d[1] * v.m[i][1] + d[2] * v.m[i][2];
}

void log_frame(uint32_t fp, double dt)
{
    static FILE* f;
    static int on = -1;
    if (on < 0) {
        const char* e = getenv("KZ_FPW_LOG");
        f = e && *e ? fopen(e, "w") : nullptr;
        on = f != nullptr;
        if (f) fprintf(f, "frame fp ticks dt shake rx ry rz cx cy cz vx vy vz bones step jerk jbone lagy lagp yaw pitch head swy swp\n");
    }
    if (!on || !fp || fp >= 0xF0000000u) return;
    static unsigned frame;
    frame++;
    const uint32_t arms = vm_read32(fp + 0x0C);
    if (!arms || arms >= 0xF0000000u || vm_read32(arms + 0xCC) != 3) return;
    const uint32_t pal = vm_read32(arms + 0x74);
    if (!pal || pal >= 0xF0000000u) return;
    const M4 view = rdm(fp + 0x1E0), draw = rdm(fp + 0xA0);
    const int32_t cam_bone = (int32_t)vm_read32(fp + 0x44);
    /* every bone in the view's frame: the root (bone 0) and the camera bone for the log, and the largest step and second
     * difference (jerk) since the frames before, with the bone that has it */
    enum { kBones = 128 };
    static double prev[2][kBones][3];
    static unsigned have;   /* frames in prev, reset when the bone count changes */
    static uint32_t last_n;
    uint32_t n = vm_read32(arms + 0x78);   /* the palette's bone count (Pose_BuildPalette 0x18E29C, pose +0x08) */
    if (n > kBones) n = kBones;
    if (n != last_n) { have = 0; last_n = n; }
    double r[3] = {0, 0, 0}, c[3] = {0, 0, 0}, w[3], o[3], step = 0, jerk = 0;
    int jbone = -1;
    for (uint32_t b = 0; b < n; b++) {
        const M4 pb = rdm(pal + 0x40u * b);
        const double origin[3] = {pb.m[3][0], pb.m[3][1], pb.m[3][2]};
        xf(draw, origin, w);
        to_view(view, w, o);
        double d2 = 0, j2 = 0;
        for (int k = 0; k < 3; k++) {
            d2 += (o[k] - prev[0][b][k]) * (o[k] - prev[0][b][k]);
            j2 += (o[k] - 2 * prev[0][b][k] + prev[1][b][k]) * (o[k] - 2 * prev[0][b][k] + prev[1][b][k]);
        }
        if (have >= 1 && sqrt(d2) > step) step = sqrt(d2);
        if (have >= 2 && sqrt(j2) > jerk) { jerk = sqrt(j2); jbone = (int)b; }
        for (int k = 0; k < 3; k++) {
            prev[1][b][k] = prev[0][b][k]; prev[0][b][k] = o[k];
            if (b == 0) r[k] = o[k];
            if ((int32_t)b == cam_bone) c[k] = o[k];
        }
    }
    /* KZ_FPW_BONES=<file> (with KZ_FPW_LOG; default off): every bone's place in the view's frame, as the log's frame
     * number (u32), the count (u32) and count x 3 f32 a frame, little-endian, for a look at which bones move unevenly */
    static FILE* fb;
    static int bon = -1;
    if (bon < 0) { const char* e = getenv("KZ_FPW_BONES"); fb = e && *e ? fopen(e, "wb") : nullptr; bon = fb != nullptr; }
    if (bon) {
        float buf[kBones * 3];
        for (uint32_t b = 0; b < n; b++) for (int k = 0; k < 3; k++) buf[b * 3 + k] = (float)prev[0][b][k];
        const uint32_t hdr[2] = {frame, n};
        fwrite(hdr, 4, 2, fb);
        fwrite(buf, 4, n * 3, fb);
    }
    if (have < 2) have++;
    uint32_t clk = vm_read32(KZ_GA(0x00828734));
    const unsigned ticks = clk && clk < 0xF0000000u ? vm_read32(clk + 0x68) : 0;
    fprintf(f, "%u %08X %u %.6f %.5f %.6f %.6f %.6f %.6f %.6f %.6f %.4f %.4f %.4f %u %.6f %.6f %d ", frame, fp, ticks,
            dt, ldf(fp + 0x2D4), r[0], r[1], r[2], c[0], c[1], c[2], view.m[3][0], view.m[3][1], view.m[3][2], n, step,
            jerk, jbone);
    /* the aim terms that feed the arms' aim variables 12 and 14 (func_001F9B30, re-kb note 31 section 5.1): lag
     * fp+0x2A8/+0x2AC, the view yaw/pitch fp+0x148/+0x14C, the body heading body+0x6C (body = fp+0x31C), sway */
    const uint32_t body = vm_read32(fp + 0x31C);
    fprintf(f, "%.6f %.6f %.6f %.6f %.6f %.6f %.6f\n", ldf(fp + 0x2A8), ldf(fp + 0x2AC), ldf(fp + 0x148), ldf(fp + 0x14C),
            body && body < 0xF0000000u ? ldf(body + 0x6C) : 0.0, ldf(fp + 0x170), ldf(fp + 0x174));
    if ((frame & 255) == 0) { fflush(f); if (fb) fflush(fb); }   /* the game ends with _exit: no close */
}

/* ---- the calmer view (view_calm.h) ---- */

bool guest_ok(uint32_t ea) { return ea && ea < 0xF0000000u; }

/* Shake and hits. The game takes the shake's amplitude as the larger of what is left of the last frame's (less dt)
 * and the list's {amplitude, seconds left} entries, which it counts down and drops itself; so for the call the list's
 * amplitudes are 0 and fp+0x2D4 alone carries the smaller one. A hit's entry {axis, seconds, length} is given a length
 * no frame can end and the time at which the turn is the smaller one. */
struct Shake {
    enum { kMax = 64 };
    uint32_t fp = 0;
    float dt = 0, amp = 0, amps[kMax], t[kMax], len[kMax];
    int n = 0, left = 0, hits = 0;

    void before(uint32_t f, float d, int pct)
    {
        const int cnt = (int)vm_read32(f + 0x2C8), h = (int)vm_read32(f + 0x2BC);
        if (cnt < 0 || cnt > kMax || h < 0 || h > kMax) return;
        fp = f; dt = d; n = cnt; hits = h;
        const uint32_t list = vm_read32(fp + 0x2D0), hl = vm_read32(fp + 0x2C4);
        amp = (float)(ldf(fp + 0x2D4) - dt);
        if (amp < 0.0f) amp = 0.0f;
        left = 0;
        for (int i = 0; i < n; i++) {
            const float a = (float)ldf(list + 8u * i);
            if (a > amp) amp = a;
            if ((float)(ldf(list + 8u * i + 4) - dt) > 0.0f) amps[left++] = a;   /* the game keeps this one */
            stf(list + 8u * i, 0.0);
        }
        if (amp > 0.0f) stf(fp + 0x2D4, (double)view_calm_shake(amp, pct) + dt);
        const double kLen = 1000.0;
        for (int i = 0; i < hits; i++) {
            const uint32_t e = hl + 0x14u * i;
            t[i] = (float)ldf(e + 0x0C); len[i] = (float)ldf(e + 0x10);
            if (!(len[i] > 0.0f) || t[i] >= len[i]) { len[i] = 0.0f; continue; }   /* over: the game drops it */
            stf(e + 0x0C, view_calm_hit_x((double)t[i] / len[i], pct) * kLen);
            stf(e + 0x10, kLen);
        }
    }
    void after()
    {
        if (!fp) return;
        stf(fp + 0x2D4, amp);
        if ((int)vm_read32(fp + 0x2C8) == left)
            for (int i = 0; i < left; i++) stf(vm_read32(fp + 0x2D0) + 8u * i, amps[i]);
        /* the hits that were over are gone; the others kept their order */
        const int now = (int)vm_read32(fp + 0x2BC);
        const uint32_t hl = vm_read32(fp + 0x2C4);
        for (int i = 0, k = 0; i < hits && k < now; i++) {
            if (len[i] == 0.0f) continue;
            stf(hl + 0x14u * k + 0x0C, (double)t[i] + dt);
            stf(hl + 0x14u * k + 0x10, len[i]);
            k++;
        }
    }
};

/* The bob: the camera bone's place in the arms' palette, which the view is built from (fp+0x220), moved for the call.
 * The arms and the weapon follow (their matrix fp+0xA0 turns the body's frame into the world's), so they stay where
 * they were on the screen. */
struct Bob {
    uint32_t fp = 0, bone = 0;
    uint32_t place[3];
    double d[3];

    static view_calm_bob* state(uint32_t fp, uint32_t arms)
    {
        static struct { uint32_t fp, arms; view_calm_bob b; } s[2];   /* one per player of a split screen */
        static unsigned next;
        for (auto& e : s) if (e.fp == fp) {
            if (e.arms != arms) { e.arms = arms; e.b.have = 0; }
            return &e.b;
        }
        auto& e = s[next++ & 1];
        e.fp = fp; e.arms = arms; e.b.have = 0;
        return &e.b;
    }
    void before(uint32_t f, double dt, int pct)
    {
        const uint32_t arms = vm_read32(f + 0x0C), idx = vm_read32(f + 0x44);
        if (!guest_ok(arms) || idx >= 0x400 || vm_read32(arms + 0xCC) != 3) return;
        const uint32_t pal = vm_read32(arms + 0x74);
        if (!guest_ok(pal)) return;
        double p[3];
        for (int i = 0; i < 3; i++) p[i] = ldf(pal + 0x40u * idx + 0x30u + 4u * i);
        view_calm_bob_step(state(f, arms), p, dt, pct, d);
        fp = f; bone = pal + 0x40u * idx + 0x30u;
        for (int i = 0; i < 3; i++) { place[i] = vm_read32(bone + 4u * i); stf(bone + 4u * i, p[i] + d[i]); }
    }
    void after()
    {
        if (!fp) return;
        for (int i = 0; i < 3; i++) vm_write32(bone + 4u * i, place[i]);
        for (int j = 0; j < 3; j++) {
            double w = ldf(fp + 0xD0 + 4u * j);
            for (int i = 0; i < 3; i++) w += d[i] * ldf(fp + 0xA0 + 0x10u * i + 4u * j);
            stf(fp + 0xD0 + 4u * j, w);
        }
    }
};

/* The weapon's lag and sway: fp+0x16C, 1 in the game, 0 has func_001F9B30 hold both at 0. Put back to 1 when the option
 * is turned on again. */
void sway(uint32_t fp)
{
    static uint32_t held[2];
    static unsigned next;
    const bool mine = held[0] == fp || held[1] == fp;
    if (!kz_weapon_sway_on) {
        if (vm_read8(fp + 0x16C)) { vm_write8(fp + 0x16C, 0); if (!mine) held[next++ & 1] = fp; }
    } else if (mine) {
        vm_write8(fp + 0x16C, 1);
        for (uint32_t& h : held) if (h == fp) h = 0;
    }
}

}  // namespace

extern "C" volatile int kz_view_shake_pct = VIEW_CALM_FULL, kz_camera_bob_pct = VIEW_CALM_FULL, kz_weapon_sway_on = 1;

void func_001FD9C0(ppu_context* ctx)
{
    const uint32_t fp = (uint32_t)ctx->gpr[3];
    const double dt = ctx->fpr[1];
    const int shake_pct = kz_view_shake_pct, bob_pct = kz_camera_bob_pct;
    /* a dead body's camera (body+0x68 = 0) is another path of the function, which uses none of this */
    const uint32_t body = guest_ok(fp) ? vm_read32(fp + 0x31C) : 0;
    const bool alive = guest_ok(body) && vm_read32(fp + 0x3C) && vm_read8(body + 0x68);
    Shake s;
    Bob b;
    if (alive) sway(fp);
    if (alive && shake_pct < VIEW_CALM_FULL) s.before(fp, (float)dt, shake_pct);
    if (alive && bob_pct < VIEW_CALM_FULL) b.before(fp, dt, bob_pct);
    func_001FD9C0_lifted(ctx);
    b.after();
    s.after();
    log_frame(fp, dt);
}
