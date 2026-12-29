/*
 * Pose_BuildPalette func_0018E29C, wrapped. See native_ppu.h.
 *
 * It writes a skinned model's bone palette in place (re-kb: callers SkinnedMeshInstance::OnMsgUpdate 0x1A0C14,
 * Anim_EvaluatePose 0x1B81B8, 0x1BD380, Face_Apply 0x1F4630). The first call of each frame waits for jm_gfx's
 * skinning jobs of the frame before (kz_skin_palette, native/jm.c), which read those palettes; the body is the
 * lifted one, unchanged.
 */
#include "native_ppu.h"

/* native/jm.c; weak, jm.c is built with the SPU lift */
extern "C" void kz_skin_palette(void) __attribute__((weak));

void func_0018E29C(ppu_context* ctx)
{
    if (kz_skin_palette) kz_skin_palette();
    func_0018E29C_lifted(ctx);
}
