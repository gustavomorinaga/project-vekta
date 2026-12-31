"""The letters the port can show in the game's menus and subtitles, read from port/kz1hd/letters.h (the table and why
are there). lacks(text) gives the ones it cannot, which show as "?"."""
import re
from pathlib import Path

HEADER = Path(__file__).resolve().parent.parent / 'port' / 'kz1hd' / 'letters.h'
KEPT = {*range(0xC0, 0xFF), 0xA1, 0xAB, 0xAE, 0xB0, 0xBB, 0xBF} - {0xC6, 0xD0, 0xD7, 0xDD, 0xDE, 0xE6, 0xF0, 0xF7, 0xFD, 0xFE}


def table():
    text = HEADER.read_text(encoding='utf-8')
    part = text.split('/* table: drawn */')[1].split('/* table: end */')[0]
    return {*map(chr, KEPT), *(chr(int(cp, 16)) for cp in re.findall(r'\{ 0x([0-9A-F]{4}), ', part))}


_known = None


def lacks(text):
    global _known
    if _known is None:
        _known = table()
    return [c for c in text if c > '~' and c not in _known]
