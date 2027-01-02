/* pad_triggers.h (ps3recomp patch 4030): the bytes of each feel, the packet for a DualSense's two triggers and the
 * press point. The expected bytes were worked out by hand from the layout: a kind, ten places as bits, three bits of
 * force for each place. */
#include <stdio.h>
#include <string.h>
#include "pad_triggers.h"

static int fails;
static void expect_bytes(const char* what, const unsigned char* got, const unsigned char* want, int n)
{
    if (!memcmp(got, want, (size_t)n)) { printf("ok   %s\n", what); return; }
    fails++;
    fprintf(stderr, "FAIL %s:", what);
    for (int i = 0; i < n; i++) fprintf(stderr, " %02X%s", got[i], got[i] == want[i] ? "" : "!");
    fprintf(stderr, "\n");
}
static void feel(const char* what, PadFeel f, int strength, const char* want)
{
    unsigned char b[PAD_FEEL_BYTES], w[PAD_FEEL_BYTES];
    memset(b, 0xCC, sizeof b);
    pad_feel_bytes(&f, strength, b);
    for (int i = 0; i < PAD_FEEL_BYTES; i++) { unsigned v = 0; sscanf(want + 3 * i, "%2x", &v); w[i] = (unsigned char)v; }
    expect_bytes(what, b, w, PAD_FEEL_BYTES);
}
static void check(const char* what, int got, int want)
{
    if (got == want) printf("ok   %s\n", what);
    else { fails++; fprintf(stderr, "FAIL %s: %d, want %d\n", what, got, want); }
}
static int raw(int percent) { return (percent * 32767 + 99) / 100; }

int main(void)
{
    const PadFeel none = { 0 }, shot5 = { PAD_FEEL_SHOT, 3, 5, 5, 0, 1 }, shot8 = { PAD_FEEL_SHOT, 3, 7, 8, 0, 1 };
    const PadFeel buzz = { PAD_FEEL_BUZZ, 2, 0, 4, 12, 1 }, pedal = { PAD_FEEL_PEDAL, 1, 0, 4, 0, 0 };
    feel("loose", none, 3, "05 00 00 00 00 00 00 00 00 00 00");
    feel("strength 0 is loose", shot8, 0, "05 00 00 00 00 00 00 00 00 00 00");
    feel("a feel without force is loose", (PadFeel){ PAD_FEEL_SHOT, 3, 7, 0, 0, 1 }, 3, "05 00 00 00 00 00 00 00 00 00 00");
    feel("a kind the controller has not is loose", (PadFeel){ 9, 3, 7, 8, 0, 1 }, 3, "05 00 00 00 00 00 00 00 00 00 00");
    feel("shot 3 to 5, force 5, medium", shot5, 2, "25 28 00 03 00 00 00 00 00 00 00");
    feel("shot 3 to 7, force 8, strong", shot8, 3, "25 88 00 07 00 00 00 00 00 00 00");
    feel("shot 3 to 7, force 8, light", shot8, 1, "25 88 00 03 00 00 00 00 00 00 00");
    feel("shot places are kept in 2 to 8", (PadFeel){ PAD_FEEL_SHOT, 9, 0, 9, 0, 0 }, 3, "25 80 01 07 00 00 00 00 00 00 00");
    feel("buzz from 2, force 4, 12 a second, medium", buzz, 2, "26 FC 03 80 24 49 12 00 00 0C 00");
    feel("pedal from 1, force 4, medium", pedal, 2, "21 FE 03 48 92 44 12 00 00 00 00");
    feel("pedal at the very end", (PadFeel){ PAD_FEEL_PEDAL, 9, 0, 1, 0, 0 }, 1, "21 00 02 00 00 00 00 00 00 00 00");

    unsigned char l[PAD_FEEL_BYTES], r[PAD_FEEL_BYTES], e[PAD_TRIGGER_PACKET], w[PAD_TRIGGER_PACKET] = { 0 };
    pad_feel_bytes(&buzz, 2, l);
    pad_feel_bytes(&shot5, 2, r);
    w[0] = 0x0C; memcpy(w + 10, r, sizeof r); memcpy(w + 21, l, sizeof l);
    memset(e, 0xCC, sizeof e);
    pad_trigger_packet(l, r, 0, 0, 0x0300, e);
    expect_bytes("packet: R2 at 10, L2 at 21, nothing about the motors", e, w, sizeof e);
    w[0] = 0x0E; w[2] = 0x40; w[3] = 0x80; w[38] = 0x04;
    pad_trigger_packet(l, r, 0x8000, 0x4000, 0x0224, e);
    expect_bytes("packet: the motors, firmware 2.24", e, w, sizeof e);
    w[0] = 0x0F; w[2] = 0x20; w[3] = 0x40; w[38] = 0;
    pad_trigger_packet(l, r, 0x8000, 0x4000, 0x0200, e);
    expect_bytes("packet: the motors, older firmware", e, w, sizeof e);
    pad_trigger_packet(l, r, 0x8000, 0x4000, 0, e);
    expect_bytes("packet: the motors, firmware not known", e, w, sizeof e);

    check("shot 3 to 5: 49 % is in front of the click", pad_feel_press(&shot5, raw(49), 0, 1), 0);
    check("shot 3 to 5: 50 % is the click", pad_feel_press(&shot5, raw(50), 0, 1), 1);
    check("... held down to 26 %", pad_feel_press(&shot5, raw(26), 1, 1), 1);
    check("... let go at 24 %", pad_feel_press(&shot5, raw(24), 1, 1), 0);
    check("buzz from 2: 19 %", pad_feel_press(&buzz, raw(19), 0, 1), 0);
    check("buzz from 2: 20 %", pad_feel_press(&buzz, raw(20), 0, 1), 1);
    check("a pull the pad itself does not count stays none", pad_feel_press(&shot5, raw(60), 0, 0), 0);
    check("a pedal leaves the pad's rule: pressed", pad_feel_press(&pedal, raw(10), 0, 1), 1);
    check("a pedal leaves the pad's rule: not pressed", pad_feel_press(&pedal, raw(5), 1, 0), 0);
    check("loose leaves the pad's rule", pad_feel_press(&none, raw(10), 0, 1), 1);
    if (fails) return 1;
    puts("test_pad_triggers: ok");
    return 0;
}
