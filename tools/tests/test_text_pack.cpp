/* Translation packs (port/kz1hd/text_pack.h): the manifest, what each row of text.tsv replaces, the texts the game
 * must not get, the folder scan and the PC page's rows. With a folder on the command line it prints what the port
 * reads from the packs in it (tools/tests/test_translation.py). */
#include "text_pack.h"
#include "subtitle_pack.h"
#include <cstdio>
#include <fstream>

static int fails;
static void is(const char* what, const std::string& got, const std::string& want)
{
    if (got != want) { fprintf(stderr, "FAIL: %s = \"%s\", want \"%s\"\n", what, got.c_str(), want.c_str()); fails++; }
    else printf("ok   %s\n", what);
}
static std::string or_none(const std::string* s) { return s ? *s : "(none)"; }
static std::string join(const std::vector<std::string>& v) { std::string s; for (auto& x : v) s += (s.empty() ? "" : ";") + x; return s; }

static int print(const char* dir)
{
    for (const tp::Pack& p : tp::scan(dir)) {
        std::string d;
        if (!tp::read_file(std::filesystem::path(dir) / p.id / "text.tsv", d)) return 1;
        const tp::Texts t = tp::texts(d);
        printf("%s|%s|%s|%s|%s|%s|%u|%zu|%zu|%u\n", p.id.c_str(), p.name.c_str(), p.code.c_str(), p.base.c_str(), p.authors.c_str(),
               p.version.c_str(), t.line_count, t.menu.size(), t.page.size(), t.skipped);
    }
    return 0;
}

int main(int argc, char** argv)
{
    if (argc > 1) return print(argv[1]);
    const tp::Pack p = tp::manifest("pt-br", "\xEF\xBB\xBF[pack]\r\n; a note\nName = Portugu\xC3\xAAs (Brasil)\r\n base=EN-GB \nauthors = A, B = C\nversion=1.2\nnonsense\n");
    is("manifest", p.name + "|" + p.code + "|" + p.base + "|" + p.authors + "|" + p.version, "Portugu\xC3\xAAs (Brasil)|pt-br|en-gb|A, B = C|1.2");
    is("its value and language", p.ini() + "|" + p.game(), "pack:pt-br|English");
    const tp::Pack bare = tp::manifest("My_Pack", "base = klingon\n");
    is("nothing given", bare.name + "|" + bare.code + "|" + bare.base, "My_Pack|my_pack|en");
    is("a name the menu can show", p.label(), "Portugu\xC3\xAAs (Brasil)");
    is("a Russian one", tp::manifest("ru", "name = \xD0\xA0\xD1\x83\xD1\x81").label(), "\xD0\xA0\xD1\x83\xD1\x81");
    is("one with letters it lacks", tp::manifest("el", "name = \xCE\xA9").label(), "el");
    is("one with a list's mark", tp::manifest("x", "name = a;b").label(), "x");
    is("folder names", std::to_string(tp::valid_id("pt-br")) + std::to_string(tp::valid_id("..")) + std::to_string(tp::valid_id("a/b")) +
       std::to_string(tp::valid_id("")) + std::to_string(tp::valid_id("a b")) + std::to_string(tp::valid_id(".git")), "100000");

    const tp::Texts t = tp::texts(
        "\xEF\xBB\xBF# comment\n01_a_1\tOl\xC3\xA1\r\n01_b_2\t\n01_c_3\t   \n$PauseMenu.Resume\tContinuar\n$pausemenu.QUIT\tSair\n"
        "$NoTable\tx\n$FrontEnd.Two\ta\tb\n@Display Mode\tModo de tela\n@TROPHIES\tTROF\xC3\x89US\n@Trophies\tTrof\xC3\xA9us\n@Glow\ta;b\n@V-Sync\t<b>\n"
        "trophy.07.name\tSete\nTrophy.07.Detail\tFa\xC3\xA7" "a|isso\nno tab\n\tno name\n01_a_1\tOl\xC3\xA1!\n");
    is("a menu text, Latin-1, any case", or_none(t.menu_text("PauseMenu", "resume")) + or_none(t.menu_text("PAUSEMENU", "Quit")), "ContinuarSair");
    is("another table", or_none(t.menu_text("FrontEnd", "Resume")), "(none)");
    is("a text of the page", or_none(t.page_text("Display Mode")), "Modo de tela");
    is("two texts that differ in case only", or_none(t.page_text("TROPHIES")) + or_none(t.page_text("Trophies")), "TROF\xC3\x89USTrof\xC3\xA9us");
    is("texts that would break the row", or_none(t.page_text("Glow")) + or_none(t.page_text("V-Sync")), "(none)(none)");
    is("a trophy", or_none(t.trophy(7, "name")) + or_none(t.trophy(7, "detail")) + or_none(t.trophy(8, "name")), "SeteFa\xC3\xA7" "a|isso(none)");
    is("rows skipped", std::to_string(t.skipped), "6");
    is("the spoken lines, empty ones left out", t.lines, "01_a_1\tOl\xC3\xA1\n01_a_1\tOl\xC3\xA1!\n");

    /* the base language's lines come first (kz_subtitle_rows) */
    const std::string rows = "01_a_1\tHello\n01_b_2\tBye\n" + t.lines;
    struct subtitle_pack sp;
    subtitle_pack_parse(&sp, rows.data(), rows.size());
    is("a translated line", subtitle_pack_find(&sp, "01_a_1"), "Ol\xE1!");
    is("one the pack lacks", subtitle_pack_find(&sp, "01_b_2"), "Bye");
    subtitle_pack_free(&sp);

    is("page: the pack's text", tp::page_text(p, t, "Display Mode"), "Modo de tela");
    is("page: the table's for the pack's code", tp::page_text(tp::manifest("x", "code = fr"), t, "Locked"), "Verrouill\xC3\xA9");
    is("page: the English", tp::page_text(p, t, "Resolution"), "Resolution");
    const tl::Words w = tl::make_words([&](const char* en) { return tp::page_text(p, t, en); });
    is("trophy words", std::string(w.trophies) + "|" + w.page + "|" + w.grade[1], "TROF\xC3\x89US|Trof\xC3\xA9us|SILVER");

    is("formats", tp::formats("%s has %i of %%, 100% sure, %5.2f %"), "%s %i %% %5.2f ");
    is("fits", std::to_string(tp::fits("Hi %s<line>", "Oi<line> %s")) + std::to_string(tp::fits("Hi %s", "Oi")) + std::to_string(tp::fits("Hi", "Oi %s")) +
       std::to_string(tp::fits("Hi %s %i", "Oi %i %s")) + std::to_string(tp::fits("a", "a <line")) + std::to_string(tp::fits("a", "a <<b>")) +
       std::to_string(tp::fits("100%", "100% ")) , "1000001");
    is("a > alone", std::to_string(tp::fits("a", "a > b")), "1");

    namespace fs = std::filesystem;
    const fs::path dir = fs::path(argv[0]).parent_path() / "translations";
    is("no folder", std::to_string(tp::scan(dir).size()), "0");
    for (const char* id : { "pt-br", "de-new", "no manifest", "half" }) fs::create_directories(dir / id);
    for (const char* id : { "pt-br", "de-new", "no manifest" }) std::ofstream(dir / id / "text.tsv") << "01_a_1\tx\n";
    std::ofstream(dir / "pt-br" / "pack.ini") << "name = PT\n";
    std::ofstream(dir / "de-new" / "pack.ini") << "name = DE\n";
    std::ofstream(dir / "no manifest" / "pack.ini") << "name = space\n";
    std::ofstream(dir / "half" / "pack.ini") << "name = no texts\n";
    std::ofstream(dir / "pack.ini") << "name = a file\n";
    const std::vector<tp::Pack> packs = tp::scan(dir);
    lang::Row r = lang::row("voices", "Same", false, "voices", [](const char* g) { return std::string(g) == "English"; });
    tp::add_to_row(r, packs, "voices");
    is("the row", join(r.ini) + "|" + join(r.label), "voices;en;pack:de-new;pack:pt-br|Same;English;DE;PT");
    is("the chosen one", std::to_string(r.index("pack:pt-br")), "3");
    lang::Row gone = lang::row("voices", "Same", false, "pack:old", [](const char*) { return false; });
    tp::add_to_row(gone, packs, "pack:old");
    is("a chosen pack that is gone stays", gone.ini.back() + "|" + gone.label.back() + "|" + std::to_string(gone.index("pack:old")), "pack:old|old|3");
    is("found by its value", tp::find(packs, "pack:pt-br") ? tp::find(packs, "pack:pt-br")->name : "", "PT");
    is("not a pack", tp::find(packs, "pt-br") || tp::is_pack("en") || !tp::is_pack("pack:x") ? "yes" : "no", "no");
    if (!fails) puts("text pack: all good");
    return fails != 0;
}
