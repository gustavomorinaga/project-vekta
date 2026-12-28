#!/usr/bin/env python3
"""Writes one language's subtitles from the player's own copy of the game as a subtitle pack (port/kz1hd/subtitle_pack.h).

Usage: tools/subtitle_export.py <data_ps3.psarc> <English|French|Spanish|...> <out.tsv>

Reads every lump Custom.<language>.* (the story parts, the movies, the multiplayer talk) and writes one line per
spoken line: its name, a tab, its subtitle. The output is the game's text: keep it in work/, never commit or share it.
Then play with it: KZ_SUBTITLE_PACK=<out.tsv> tools/play.sh
"""
import os
import struct
import subprocess
import sys
import tempfile

MAGIC = b'Core<1.79><PSX3>'


def lines(d):
    """(name, subtitle) of every AITalkState and RadioMessage in the .core file d (docs/dev/formats.md, "Core container")."""
    if d[:16] != MAGIC:
        raise ValueError('not a Core<1.79><PSX3> file')

    def u32(o):
        return struct.unpack_from('>I', d, o)[0]

    end = 24 + u32(20)
    o, strings = 28, []
    for _ in range(u32(24)):
        n = u32(o)
        strings.append(d[o + 4:o + 4 + n].decode('latin1'))
        o = (o + 4 + n + 3) & ~3
    o = end
    out = []
    while (size := u32(o)) != 0xFFFFFFFF:
        h, o = o + 4, o + 4 + size
        cls, count, nprops = strings[u32(h)], u32(h + 4), u32(h + 12)
        props = [(strings[u32(h + 16 + i * 16)], bytes(c & 0x7F for c in d[h + 20 + i * 16:h + 24 + i * 16]))
                 for i in range(nprops)]
        h += 16 + nprops * 16
        guid, stream = u32(h), u32(h + 4)
        h += 8
        row = 8 + 16 * bool(guid) + 8 * bool(stream)
        if stream and (o - h) - count * row >= 16:   # classes with an extra start, end pair
            row += 8
        # the classes with a spoken line, by how many list properties they have (AITalkState: General.Next States)
        lists = 1 if cls.startswith('AITalkState') else 0 if cls == 'RadioMessage' else None
        for i in range(count):
            o = (o + 15) & ~15
            if lists is not None:
                # The length of each list property, then the properties in the schema's order: a BOOL is one byte,
                # everything up to the subtitle a 4-aligned word (strings by index).
                at, word = o + 4 * lists, {}
                for prop, tag in props:
                    if tag == b'BOOL':
                        at += 1
                        continue
                    at = (at + 3) & ~3
                    word[prop] = u32(at)
                    at += 4
                    if prop == 'General.Subtitle':
                        break
                out.append((strings[word['General.Name']], strings[word['General.Subtitle']]))
            o = (o + u32(h + i * row) + 15) & ~15
    if o + 4 != len(d):
        raise ValueError('bytes left after the last group')
    return out


def export(psarc, language):
    ls = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'psarc_ls.py')
    rows = {}
    with tempfile.TemporaryDirectory() as tmp:
        part = f'LocalCache.PS3/Lumps/Custom.{language}.'
        got = subprocess.run([sys.executable, ls, psarc, tmp, part], check=True, capture_output=True, text=True)
        for path in sorted(p for p in got.stdout.splitlines() if p.endswith('.core')):
            with open(path, 'rb') as f:
                for name, text in lines(f.read()):
                    if not name or not text:
                        continue
                    if any(c in name + text for c in '\t\r\n'):
                        raise ValueError(f'{os.path.basename(path)}: {name}: a tab or a line end inside the text')
                    if rows.setdefault(name, text) != text:
                        raise ValueError(f'{os.path.basename(path)}: {name}: two texts for one name')
    return rows


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    rows = export(sys.argv[1], sys.argv[2])
    if not rows:
        sys.exit(f'subtitle_export: no Custom.{sys.argv[2]}.* lines in {sys.argv[1]}')
    with open(sys.argv[3], 'w', encoding='utf-8', newline='\n') as f:
        f.write(f'# {sys.argv[2]} subtitles from the game itself: do not share this file\n')
        f.writelines(f'{n}\t{t}\n' for n, t in sorted(rows.items()))
    print(f'{len(rows)} lines: {sys.argv[3]}')


if __name__ == '__main__':
    main()
