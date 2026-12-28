/* The driver of tools/tests/test_subtitle_export.py for port/kz1hd/game_archive.h.
 *   t ARCHIVE LANGUAGE   prints the lumps Custom.<LANGUAGE>.*'s lines, "name<tab>text" in Latin-1, then "ok" or "bad"
 *   t --core FILE        the same for one .core file */
#include "game_archive.h"

static void show(const std::string& n, const std::string& t) { printf("%s\t%s\n", n.c_str(), t.c_str()); }

int main(int argc, char** argv)
{
    if (argc != 3) return 2;
    bool ok = true;
    std::string d;
    if (!strcmp(argv[1], "--core")) {
        FILE* f = fopen(argv[2], "rb");
        if (!f) return 2;
        char b[4096];
        for (size_t n; (n = fread(b, 1, sizeof b, f)) > 0;) d.append(b, n);
        fclose(f);
        ok = ga::core_lines(d, show);
    } else {
        ga::Archive a;
        ok = a.open(argv[1]);
        if (ok)
            for (const std::string& n : a.list(std::string("LocalCache.PS3/Lumps/Custom.") + argv[2] + "."))
                if (n.size() > 5 && !n.compare(n.size() - 5, 5, ".core")) ok = a.read(n, d) && ga::core_lines(d, show) && ok;
    }
    puts(ok ? "ok" : "bad");
    return 0;
}
