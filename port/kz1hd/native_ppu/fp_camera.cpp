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
 * the body heading and the sway fp+0x170/+0x174. The rest is for the camera's bob (tools/fpw_bob.py): the camera bone
 * in the body's frame fp+0x220 (its three axes m00..m22 and its place mx my mz), which the view is built from, the
 * body's speed, and what the player is doing: alive, stance (4 standing, 2 crouched, 1 prone), sprint, scope, a use
 * action (ladder, mounted gun), the weapon in hand.
 */
#include "native_ppu.h"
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
        if (f) fprintf(f, "frame fp ticks dt shake rx ry rz cx cy cz vx vy vz bones step jerk jbone lagy lagp yaw pitch head swy swp "
                       "m00 m01 m02 m10 m11 m12 m20 m21 m22 mx my mz speed alive stance sprint scope use weapon\n");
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
    fprintf(f, "%.6f %.6f %.6f %.6f %.6f %.6f %.6f", ldf(fp + 0x2A8), ldf(fp + 0x2AC), ldf(fp + 0x148), ldf(fp + 0x14C),
            body && body < 0xF0000000u ? ldf(body + 0x6C) : 0.0, ldf(fp + 0x170), ldf(fp + 0x174));
    const M4 bone = rdm(fp + 0x220);
    for (int i = 0; i < 4; i++) fprintf(f, " %.6f %.6f %.6f", bone.m[i][0], bone.m[i][1], bone.m[i][2]);
    if (body && body < 0xF0000000u)
        fprintf(f, " %.4f %u %u %u %u %u %d\n", hypot(ldf(body + 0x80), ldf(body + 0x84)), vm_read8(body + 0x68) ? 1u : 0u,
                vm_read32(body + 0x354), vm_read32(fp + 0x30) >> 2 & 1u, vm_read32(body + 0x438), vm_read32(body + 0x45C) ? 1u : 0u,
                (int32_t)vm_read32(body + 0x1AC));
    else fprintf(f, " 0 0 0 0 0 0 -1\n");
    if ((frame & 255) == 0) { fflush(f); if (fb) fflush(fb); }   /* the game ends with _exit: no close */
}

}  // namespace

void func_001FD9C0(ppu_context* ctx)
{
    const uint32_t fp = (uint32_t)ctx->gpr[3];
    const double dt = ctx->fpr[1];
    func_001FD9C0_lifted(ctx);
    log_frame(fp, dt);
}
