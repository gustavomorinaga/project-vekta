/*
 * The game's data archive (data_ps3.psarc) and its .core files, read by the port itself: which languages the player's
 * copy holds (languages.h) and the spoken lines of one of them (native_ppu/subtitle.cpp). Read only, and only the
 * player's own decrypted archive (the vfs step puts it at <VFS root>/PS3_GAME/USRDIR/data_ps3.psarc). The formats:
 * docs/dev/formats.md. Header-only and free of the game, so a host test checks it (tools/tests/test_game_archive.cpp).
 */
#pragma once

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>
#include <zlib.h>

namespace ga {

inline uint32_t be32(const unsigned char* p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
inline uint64_t be40(const unsigned char* p) { return (uint64_t)p[0] << 32 | be32(p + 1); }

class Archive {
public:
    Archive() = default;
    Archive(const Archive&) = delete;
    Archive& operator=(const Archive&) = delete;
    ~Archive() { if (f_) std::fclose(f_); }

    /* Reads the table of contents: false when the file is not there or not a zlib PSARC. */
    bool open(const char* path)
    {
        f_ = std::fopen(path, "rb");
        unsigned char h[32];
        if (!f_ || std::fread(h, 1, 32, f_) != 32 || std::memcmp(h, "PSAR", 4) || std::memcmp(h + 8, "zlib", 4)) return false;
        const uint32_t toc = be32(h + 12), row = be32(h + 16), n = be32(h + 20);
        block_ = be32(h + 24);
        if (row < 30 || !n || !block_ || block_ > 1u << 24 || toc < 32 || toc > 64u << 20 || (uint64_t)row * n > toc - 32) return false;
        std::vector<unsigned char> t(toc - 32);
        if (std::fread(t.data(), 1, t.size(), f_) != t.size()) return false;
        for (uint32_t i = 0; i < n; i++) {   /* a row: 16 bytes of hash, u32 first block, u40 size, u40 offset */
            const unsigned char* e = &t[(size_t)i * row];
            files_.push_back({ be32(e + 16), be40(e + 20), be40(e + 25) });
        }
        for (size_t o = (size_t)row * n; o + 1 < t.size(); o += 2) blocks_.push_back((uint16_t)(t[o] << 8 | t[o + 1]));
        std::string names;   /* file 0: the other files' names, a line each */
        if (!read(files_[0], names)) return false;
        size_t at = 0;
        for (uint32_t i = 1; i < n && at <= names.size(); i++) {
            size_t end = names.find('\n', at);
            if (end == std::string::npos) end = names.size();
            const size_t from = at < end && names[at] == '/' ? at + 1 : at;
            index_[names.substr(from, end - from)] = i;
            at = end + 1;
        }
        return true;
    }

    /* The names that start with `prefix`, in order. */
    std::vector<std::string> list(const std::string& prefix) const
    {
        std::vector<std::string> v;
        for (auto it = index_.lower_bound(prefix); it != index_.end() && !it->first.compare(0, prefix.size(), prefix); ++it)
            v.push_back(it->first);
        return v;
    }

    bool read(const std::string& name, std::string& out)
    {
        const auto it = index_.find(name);
        return it != index_.end() && read(files_[it->second], out);
    }

private:
    struct File { uint32_t block; uint64_t size, offset; };

    bool read(const File& e, std::string& out)
    {
        out.clear();
        if (e.size > 64u << 20) return false;   /* no text or lump is near that; the movies are */
#ifdef _WIN32
        if (_fseeki64(f_, (long long)e.offset, SEEK_SET)) return false;
#else
        if (fseeko(f_, (off_t)e.offset, SEEK_SET)) return false;
#endif
        std::vector<unsigned char> z(block_);
        for (uint32_t b = e.block; out.size() < e.size; b++) {
            if (b >= blocks_.size()) return false;
            const size_t want = std::min<uint64_t>(block_, e.size - out.size()), at = out.size();
            const size_t n = blocks_[b] ? blocks_[b] : std::min<size_t>(block_, want);   /* 0: a whole block, stored */
            if (n > z.size() || std::fread(z.data(), 1, n, f_) != n) return false;
            out.resize(at + want);
            uLongf got = (uLongf)want;
            if (blocks_[b] && uncompress((Bytef*)&out[at], &got, z.data(), (uLong)n) == Z_OK && got == want) continue;
            if (n != want) return false;   /* not zlib and not stored */
            std::memcpy(&out[at], z.data(), want);
        }
        return true;
    }

    std::FILE* f_ = nullptr;
    uint32_t block_ = 0;
    std::vector<File> files_;
    std::vector<uint16_t> blocks_;   /* each block's size in the file */
    std::map<std::string, uint32_t> index_;
};

/* Calls line(name, subtitle), both Latin-1, for every AITalkState (and subclass) and RadioMessage of the .core file d. False when it is
 * not one the game could read; what was found before the bad place has been given already. */
template <class F>
bool core_lines(const std::string& d, F&& line)
{
    const unsigned char* p = (const unsigned char*)d.data();
    const size_t size = d.size();
    if (size < 28 || std::memcmp(p, "Core<1.79><PSX3>", 16)) return false;
    bool ok = true;
    auto u32 = [&](size_t o) -> uint32_t { if (o > size || size - o < 4) { ok = false; return 0; } return be32(p + o); };
    auto up = [](size_t o, size_t n) { return (o + n - 1) & ~(n - 1); };

    std::vector<std::string> str;
    const uint32_t nstr = u32(24);
    size_t o = 28;
    for (uint32_t i = 0; i < nstr; i++) {
        const uint32_t n = u32(o);
        if (!ok || n > size - o - 4) return false;
        str.emplace_back(d, o + 4, n);
        o = up(o + 4 + n, 4);
    }
    auto name = [&](uint32_t i) -> const std::string& { static const std::string none; if (i < str.size()) return str[i]; ok = false; return none; };

    for (o = 24 + (size_t)u32(20);;) {
        const uint32_t head = u32(o);
        if (!ok) return false;
        if (head == 0xFFFFFFFFu) return true;
        size_t h = o + 4;
        if (head > size - h) return false;
        o = h + head;
        const std::string cls = name(u32(h));
        const uint32_t count = u32(h + 4), nprops = u32(h + 12);
        const size_t props = h + 16;
        if (!ok || nprops > head / 16) return false;
        h = props + (size_t)nprops * 16;
        const bool guid = u32(h), stream = u32(h + 4);
        h += 8;
        size_t row = 8 + (guid ? 16 : 0) + (stream ? 8 : 0);
        if (!ok || h > o || count > (o - h) / row) return false;
        if (stream && o - h - count * row >= 16) row += 8;   /* a class with an extra start, end pair */
        /* the classes with a spoken line, by how many list properties they have (AITalkState: General.Next States) */
        const int lists = !cls.compare(0, 11, "AITalkState") ? 1 : cls == "RadioMessage" ? 0 : -1;
        for (uint32_t i = 0; i < count; i++) {
            o = up(o, 16);
            const uint32_t len = u32(h + i * row);
            if (!ok || o > size || len > size - o) return false;
            if (lists >= 0) {
                /* the length of each list property, then the properties in the schema's order: a BOOL is one byte,
                 * everything up to the subtitle a 4-aligned word (strings by index) */
                size_t at = o + 4 * (size_t)lists;
                std::string who, text;
                bool found = false;
                for (uint32_t k = 0; k < nprops; k++) {
                    const unsigned char* t = p + props + k * 16 + 4;
                    if ((t[0] & 0x7F) == 'B' && (t[1] & 0x7F) == 'O' && (t[2] & 0x7F) == 'O') { at++; continue; }
                    at = up(at, 4);
                    const std::string& prop = name(u32(props + k * 16));
                    if (prop == "General.Name") who = name(u32(at));
                    else if (prop == "General.Subtitle") { text = name(u32(at)); found = true; break; }
                    at += 4;
                }
                if (!ok || !found) return false;
                if (!who.empty() && !text.empty()) line(who, text);
            }
            o = up(o + len, 16);
        }
    }
}

}   // namespace ga
