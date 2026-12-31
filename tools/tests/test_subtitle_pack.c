/* Subtitle packs (port/kz1hd/subtitle_pack.h, native_ppu/subtitle.cpp): the file's rules, the letters the game can
 * and cannot draw, and the lookup by a line's name. With a file and names on the command line it prints the texts
 * instead (tools/tests/test_subtitle_export.py reads an exported file back through it). */
#include <stdio.h>
#include "subtitle_pack.h"

static int fails;
static void is(const char* what, const char* got, const char* want)
{
    if ((!got) != (!want) || (got && strcmp(got, want))) {
        fprintf(stderr, "FAIL: %s = \"%s\", want \"%s\"\n", what, got ? got : "(none)", want ? want : "(none)");
        fails++;
    } else printf("ok   %s\n", what);
}
static void num(const char* what, long got, long want)
{
    if (got != want) { fprintf(stderr, "FAIL: %s = %ld, want %ld\n", what, got, want); fails++; }
    else printf("ok   %s = %ld\n", what, got);
}

static int read_back(int argc, char** argv)
{
    static char buf[1 << 22];
    FILE* f = fopen(argv[1], "rb");
    if (!f) return 1;
    const size_t n = fread(buf, 1, sizeof buf, f);
    fclose(f);
    struct subtitle_pack p;
    if (!subtitle_pack_parse(&p, buf, n)) return 1;
    printf("%u %u %u %u\n", p.count, p.bad_lines, p.bad_letters, p.cut);
    for (int i = 2; i < argc; i++) { const char* t = subtitle_pack_find(&p, argv[i]); printf("%s\n", t ? t : "(none)"); }
    subtitle_pack_free(&p);
    return 0;
}

int main(int argc, char** argv)
{
    if (argc > 1) return read_back(argc, argv);
    static const char file[] =
        "\xEF\xBB\xBF# a comment\n"
        "01_b_2\tSecond\r\n"
        "\n"
        "01_a_1\tN\xC3\xA3o, cora\xC3\xA7\xC3\xA3o!|\xC3\x89 aqui\n"
        "no tab here\n"
        "\tno name\n"
        "empty\t\n"
        "twice\told\n"
        "TWICE\tnew\n"
        "ru\t\xD0\x94\xD0\xB0 \xE2\x80\xA6 \xF0\x9F\x98\x80.\n"
        "broken\ta\x80" "b\xC3\n"
        "tabs\tone\ttwo\n"
        "last\tno line end";
    struct subtitle_pack p;
    num("parse", subtitle_pack_parse(&p, file, sizeof file - 1), 1);
    num("lines", p.count, 8);
    num("rows skipped", p.bad_lines, 2);
    is("a line", subtitle_pack_find(&p, "01_b_2"), "Second");
    is("Portuguese letters", subtitle_pack_find(&p, "01_a_1"), "N\xE3o, cora\xE7\xE3o!|\xC9 aqui");
    is("upper or lower case", subtitle_pack_find(&p, "01_A_1"), "N\xE3o, cora\xE7\xE3o!|\xC9 aqui");
    is("the last of two", subtitle_pack_find(&p, "twice"), "new");
    is("an empty text keeps the game's", subtitle_pack_find(&p, "empty"), NULL);
    is("letters without a glyph", subtitle_pack_find(&p, "ru"), "\x82" "a ... ?.");
    is("broken UTF-8", subtitle_pack_find(&p, "broken"), "a?b?");
    is("a tab in the text", subtitle_pack_find(&p, "tabs"), "one\ttwo");
    is("no line end at the end", subtitle_pack_find(&p, "last"), "no line end");
    is("not there", subtitle_pack_find(&p, "01_a"), NULL);
    is("a comment is no line", subtitle_pack_find(&p, "# a comment"), NULL);
    num("letters replaced", p.bad_letters, 3);
    subtitle_pack_free(&p);

    num("empty file", subtitle_pack_parse(&p, "", 0), 1);
    num("its lines", p.count, 0);
    is("find in it", subtitle_pack_find(&p, "x"), NULL);
    subtitle_pack_free(&p);

    static char big[4096];
    memcpy(big, "x\t", 2); memset(big + 2, 'a', 3000);
    num("long text", subtitle_pack_parse(&p, big, 3002), 1);
    num("cut", p.cut, 1);
    num("to", (long)strlen(subtitle_pack_find(&p, "x")), SUBTITLE_TEXT_MAX);
    subtitle_pack_free(&p);
    memset(big, 'n', 100); big[100] = '\t'; big[101] = 'a';
    num("long name", subtitle_pack_parse(&p, big, 102), 1);
    num("skipped", p.bad_lines, 1);
    subtitle_pack_free(&p);
    if (!fails) puts("subtitle pack: all good");
    return fails != 0;
}
