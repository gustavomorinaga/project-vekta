#!/usr/bin/env python3
"""Writes port/kz1hd/assets/Letters-*.ttf, the fonts the added letters are drawn from (port/kz1hd/letters.h), out of
the Lato 2.015 family (tyPoland Lukasz Dziedzic, SIL OFL 1.1; Debian and Ubuntu ship it as fonts-lato).

Usage: tools/letters_font.py [FOLDER WITH Lato-Bold.ttf ...]     (needs fonttools)

Each keeps ASCII, Polish and Cyrillic only, without hints and layout tables. "Lato" is a reserved name of the licence,
so the reduced fonts carry another one; the copyright and licence lines stay. Run again only to change the letters.
"""
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

OUT = Path(__file__).resolve().parent.parent / 'port' / 'kz1hd' / 'assets'
WEIGHTS = 'Regular', 'Semibold', 'Bold', 'Heavy', 'Black'
KEEP = [*range(0x20, 0x7F), *range(0x410, 0x450), *map(ord, 'ЁёЄєІіЇїЎўҐґĄąĆćĘęŁłŃń\u00d3\u00f3ŚśŹźŻż«»–—’“”„…·')]


def main():
    src = Path(sys.argv[1] if len(sys.argv) > 1 else '/usr/share/fonts/truetype/lato')
    for w in WEIGHTS:
        f = TTFont(src / f'Lato-{w}.ttf', recalcTimestamp=False)
        lack = [chr(c) for c in KEEP if c not in f.getBestCmap()]
        if lack:
            sys.exit(f'letters_font: Lato-{w}.ttf has no {" ".join(lack)}: this is not Lato 2')
        o = subset.Options()
        o.hinting, o.layout_features, o.notdef_outline = False, [], True
        o.drop_tables += ['GPOS', 'GSUB', 'GDEF', 'DSIG', 'kern']
        o.name_IDs = [0, 13, 14]
        s = subset.Subsetter(o)
        s.populate(unicodes=KEEP)
        s.subset(f)
        for i, text in (1, f'Vekta Letters {w}'), (2, 'Regular'), (4, f'Vekta Letters {w}'), (6, f'VektaLetters-{w}'):
            f['name'].setName(text, i, 3, 1, 0x409)
        out = OUT / f'Letters-{w}.ttf'
        f.save(out)
        print(f'{out.name}: {out.stat().st_size} bytes')


if __name__ == '__main__':
    main()
