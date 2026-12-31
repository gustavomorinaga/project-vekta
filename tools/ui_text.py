#!/usr/bin/env python3
"""Writes port/kz1hd/ui_text_table.h from port/kz1hd/ui_text.tsv, the port's own texts (the PC page, the trophies)
by language.

Usage: tools/ui_text.py [--check]     (--check writes nothing and fails when the header is not up to date)

The table is UTF-8 with tabs: the first row names the columns (en, then kz1hd_pc.ini codes such as fr or pt-br), each
other row is one text. An empty cell shows the English. Checked: every text the code names with U("..."), UI_NAME("...")
or UL("a;b;c") has a row and no row is left unused, no text twice, no character the menu reads as markup, and no letter the game cannot show (letters.py).
"""
import re
import sys
from pathlib import Path

from letters import lacks

ROOT = Path(__file__).resolve().parent.parent
TSV = ROOT / 'port' / 'kz1hd' / 'ui_text.tsv'
OUT = ROOT / 'port' / 'kz1hd' / 'ui_text_table.h'
SOURCES = [ROOT / 'port' / 'kz1hd' / n for n in ('pcoptions.cpp', 'trophy_list.h')]


def used(text):
    names = set(re.findall(r'\b(?:U|UI_NAME)\("([^"]+)"\)', text))
    for m in re.findall(r'\bUL\("([^"]+)"\)', text):
        names.update(m.split(';'))
    return names


def load(text):
    rows = [line.split('\t') for line in text.splitlines()]
    codes, body, bad = rows[0], rows[1:], []
    if codes[0] != 'en' or len(set(codes)) != len(codes) or not all(re.fullmatch(r'[a-z]{2}(-[a-z]{2})?', c) for c in codes):
        bad.append(f'the first row must be en and then language codes, each once: {codes}')
    seen = set()
    for n, row in enumerate(body, 2):
        if len(row) > len(codes):
            bad.append(f'line {n}: {len(row)} cells for {len(codes)} columns')
        row += [''] * (len(codes) - len(row))
        if not row[0] or row[0] in seen:
            bad.append(f'line {n}: no English text, or one already there: {row[0]!r}')
        seen.add(row[0])
        for code, cell in zip(codes, row):
            if re.search(r'[;|$<>"\\\r]', cell) or cell != cell.strip():
                bad.append(f'line {n}, {code}: one of ; | $ < > " \\ or a space at an end: {cell!r}')
            if lacks(cell) or any(c < ' ' for c in cell):
                bad.append(f'line {n}, {code}: a letter the game cannot show ({"".join(lacks(cell))}): {cell!r}')
    return codes, body, bad


def header(codes, body):
    def c(s):
        # an octal escape is at most three digits, so the next character never joins it
        return '"' + ''.join(chr(b) if b < 0x80 else f'\\{b:03o}' for b in s.encode()) + '"'
    out = ['// Written by tools/ui_text.py from ui_text.tsv; never edit it by hand.', '#pragma once', '',
           f'inline constexpr int kUiCols = {len(codes)};',
           f'inline constexpr const char* kUiCodes[kUiCols] = {{ {", ".join(map(c, codes))} }};',
           'inline constexpr const char* kUiText[][kUiCols] = {']
    out += [f'    {{ {", ".join(map(c, row))} }},' for row in body]
    return '\n'.join([*out, '};', ''])


def main():
    codes, body, bad = load(TSV.read_text(encoding='utf-8'))
    names, rows = set().union(*(used(p.read_text(encoding='utf-8')) for p in SOURCES)), {r[0] for r in body}
    bad += [f'the code names a text without a row: {n!r}' for n in sorted(names - rows)]
    bad += [f'a row the code does not name: {n!r}' for n in sorted(rows - names)]
    if bad:
        sys.exit('ui_text: ' + '\nui_text: '.join(bad))
    text = header(codes, body)
    if '--check' in sys.argv[1:]:
        if not OUT.exists() or OUT.read_text(encoding='utf-8') != text:
            sys.exit('ui_text: port/kz1hd/ui_text_table.h is not what tools/ui_text.py writes: run it and commit it')
        print(f'ui_text: {len(body)} texts, {len(codes)} language(s), up to date')
        return
    OUT.write_text(text, encoding='utf-8')
    print(f'wrote {OUT.relative_to(ROOT)}: {len(body)} texts, {len(codes)} language(s)')


if __name__ == '__main__':
    main()
