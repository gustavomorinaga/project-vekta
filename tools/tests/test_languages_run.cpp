/* The driver of tools/tests/test_subtitle_export.py for port/kz1hd/languages.cpp: t VFS_ROOT LANGUAGE... prints, for each
 * language, "LANGUAGE <menus> <speech> <bytes of subtitle rows> <the choice kept as the subtitles'>". */
#include "languages_api.h"
#include <cstdio>

extern "C" { const char* ppu_vfs_root; }

int main(int argc, char** argv)
{
    if (argc < 3) return 2;
    ppu_vfs_root = argv[1];
    for (int i = 2; i < argc; i++) {
        kz_subtitle_language_set(argv[i]);
        printf("%s %d %d %d %s\n", argv[i], kz_language_menus(argv[i]), kz_language_speech(argv[i]),
               (int)kz_subtitle_rows(argv[i]).size(), kz_arriving_subtitles().c_str());
    }
    return 0;
}
