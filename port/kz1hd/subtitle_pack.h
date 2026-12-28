/*
 * A subtitle pack: the game's spoken lines in another language, by the line's name (native_ppu/subtitle.cpp).
 *
 * Every spoken line is an AITalkState object with a name ("11_Sanchez_1"), a subtitle and a sound, and its name is
 * the same in every language of the game: 2,229 lines in English, French and Spanish, none of them missing in one
 * and no name used twice (US data, 2026-12-28). So the name alone says which text replaces which.
 *
 * The file is UTF-8 text, one line per spoken line: the name, a tab, the text ("|" breaks the line in a movie).
 * Empty lines and lines starting with # are skipped; a second line with the same name replaces the first. The game
 * draws one byte per letter (Latin-1), so the text is converted here, and a letter it cannot draw becomes "?".
 * tools/subtitle_export.py writes such a file from one of the game's own languages.
 */
#ifndef KZ_SUBTITLE_PACK_H
#define KZ_SUBTITLE_PACK_H
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define SUBTITLE_TEXT_MAX 511u   /* the game's longest is 126; a longer one is cut */
#define SUBTITLE_NAME_MAX 63u    /* the game's longest is under 40; a longer one is not a line's name */

struct subtitle_line { const char* name; const char* text; uint32_t order; };
struct subtitle_pack {
    char* data;                  /* the file, cut into strings in place */
    struct subtitle_line* line;  /* sorted by name */
    uint32_t count;
    uint32_t bad_lines;          /* no tab, no name or too long a name: skipped */
    uint32_t bad_letters;        /* letters the game's fonts cannot draw */
    uint32_t cut;                /* texts over SUBTITLE_TEXT_MAX */
};

static inline int subtitle_lower(unsigned char c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

/* The order of two names, upper and lower case the same, as the game compares them (func_000ABB50) */
static inline int subtitle_name_cmp(const char* a, const char* b)
{
    for (;; a++, b++) {
        const int x = subtitle_lower((unsigned char)*a), y = subtitle_lower((unsigned char)*b);
        if (x != y) return x < y ? -1 : 1;
        if (!x) return 0;
    }
}

static inline int subtitle_line_cmp(const void* pa, const void* pb)
{
    const struct subtitle_line *a = (const struct subtitle_line*)pa, *b = (const struct subtitle_line*)pb;
    const int c = subtitle_name_cmp(a->name, b->name);
    return c ? c : a->order < b->order ? -1 : a->order > b->order;
}

/* UTF-8 to Latin-1 in place (the result is never longer); returns how many letters became "?". */
static inline uint32_t subtitle_latin1(char* s)
{
    uint32_t bad = 0;
    unsigned char *in = (unsigned char*)s, *out = (unsigned char*)s;
    while (*in) {
        const unsigned char c = *in++;
        if (c < 0x80) { *out++ = c; continue; }
        uint32_t cp = c < 0xC0 ? 0xFFFFFFFFu : c & (c < 0xE0 ? 0x1Fu : c < 0xF0 ? 0x0Fu : 0x07u);
        while ((*in & 0xC0) == 0x80) { if (!(cp >> 21)) cp = cp << 6 | (*in & 0x3Fu); in++; }
        if (cp >= 0xA0 && cp <= 0xFF) *out++ = (unsigned char)cp;
        else { *out++ = '?'; bad++; }
    }
    *out = 0;
    return bad;
}

static inline void subtitle_pack_free(struct subtitle_pack* p)
{
    free(p->data); free(p->line);
    memset(p, 0, sizeof *p);
}

/* Reads a pack from the n bytes at src; 0 if there is no memory. An empty pack is valid. */
static inline int subtitle_pack_parse(struct subtitle_pack* p, const void* src, size_t n)
{
    memset(p, 0, sizeof *p);
    size_t rows = 1;
    for (size_t i = 0; i < n; i++) rows += ((const char*)src)[i] == '\n';
    p->data = (char*)malloc(n + 1);
    p->line = (struct subtitle_line*)malloc(rows * sizeof *p->line);
    if (!p->data || !p->line) { subtitle_pack_free(p); return 0; }
    if (n) memcpy(p->data, src, n);
    p->data[n] = 0;
    for (size_t i = 0; i < n; i++) if (!p->data[i]) p->data[i] = ' ';   /* no string ends inside the file */

    char* s = p->data;
    if (n >= 3 && !memcmp(s, "\xEF\xBB\xBF", 3)) s += 3;   /* Windows editors' byte order mark */
    while (s && *s) {
        char* end = strchr(s, '\n');
        char* next = end ? end + 1 : NULL;
        if (!end) end = s + strlen(s);
        if (end > s && end[-1] == '\r') end--;
        *end = 0;
        char* tab = strchr(s, '\t');
        if (*s && *s != '#') {
            if (!tab || tab == s || (size_t)(tab - s) > SUBTITLE_NAME_MAX) p->bad_lines++;
            else {
                *tab = 0;
                p->bad_letters += subtitle_latin1(tab + 1);
                if (strlen(tab + 1) > SUBTITLE_TEXT_MAX) { tab[1 + SUBTITLE_TEXT_MAX] = 0; p->cut++; }
                struct subtitle_line* l = &p->line[p->count];
                l->name = s; l->text = tab + 1; l->order = p->count++;
            }
        }
        s = next;
    }
    if (p->count) qsort(p->line, p->count, sizeof *p->line, subtitle_line_cmp);
    uint32_t kept = 0;   /* of lines with one name, the last in the file */
    for (uint32_t i = 0; i < p->count; i++)
        if (i + 1 == p->count || subtitle_name_cmp(p->line[i].name, p->line[i + 1].name)) p->line[kept++] = p->line[i];
    p->count = kept;
    return 1;
}

/* The pack's text for the line `name`, or NULL when the pack does not have it (or has it empty). */
static inline const char* subtitle_pack_find(const struct subtitle_pack* p, const char* name)
{
    uint32_t lo = 0, hi = p->count;
    while (lo < hi) {
        const uint32_t mid = lo + (hi - lo) / 2;
        const int c = subtitle_name_cmp(name, p->line[mid].name);
        if (!c) return *p->line[mid].text ? p->line[mid].text : NULL;
        if (c < 0) hi = mid; else lo = mid + 1;
    }
    return NULL;
}
#endif
