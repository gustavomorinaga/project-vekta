#!/usr/bin/env python3
"""Makes, checks and exports a translation pack for the port (docs/TRANSLATING.md; port/kz1hd/text_pack.h).

  tools/translation.py new ID [--name NAME] [--code CODE] [--base en] [--game DATA] [--trp TRP] [--from TEXT.TSV]
      Writes work/translations/ID/: pack.ini, and work.tsv with a row per text of the game: its name, the original,
      your translation (empty). Run again it keeps what you translated. --from takes the translations of a pack.
  tools/translation.py check ID [--game DATA]
      What is missing, the letters the game cannot show, broken codes, texts that are too long. Fails on errors.
  tools/translation.py export ID [--out FOLDER]
      Checks, then writes the pack to share: FOLDER/ID/pack.ini and text.tsv (default: work/vfs/translations, where
      the game of this folder finds it). It holds your texts only.

ID is the pack's folder name (pt-br); a path to a folder works too. DATA is your own data_ps3.psarc (default
work/vfs/PS3_GAME/USRDIR/data_ps3.psarc) and TRP your TROPHY.TRP. work.tsv holds the game's own texts: it is for you
only, never share it. Only the exported pack is yours to give away.
"""
import argparse
import os
import re
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, 'tools'), os.path.join(ROOT, 'tools', 'release')]
import rl_list  # noqa: E402
import subtitle_export  # noqa: E402
import ui_text  # noqa: E402
from letters import lacks  # noqa: E402

GAME = os.path.join(ROOT, 'work', 'vfs', 'PS3_GAME')
PSARC = os.path.join(GAME, 'USRDIR', 'data_ps3.psarc')
TRP = os.path.join(GAME, 'TROPDIR', 'NPWR03819_00', 'TROPHY.TRP')
WORK = os.path.join(ROOT, 'work', 'translations')
OUT = os.path.join(ROOT, 'work', 'vfs', 'translations')
# kz1hd_pc.ini's value of a base language: the game's name, the trophy set's file (languages.h)
BASES = {'en': ('English', 'TROP.SFM'), 'en-gb': ('English', 'TROP.SFM'), 'fr': ('French', 'TROP_02.SFM'),
         'es': ('Spanish', 'TROP_03.SFM'), 'de': ('German', 'TROP_04.SFM'), 'it': ('Italian', 'TROP_05.SFM'),
         'nl': ('Dutch', 'TROP_06.SFM')}
LINE_MAX, MENU_MAX = 126, 1114   # the game's own longest spoken line and menu text (US data, 2026-12-28 and 12-31)
LINE_CUT, MENU_CUT, NAME_CUT = 511, 2047, 63   # subtitle_pack.h and text_pack.h cut or skip above these
LAST = ('MemoryCard', 'Online')  # tables of the console's memory card and online play, after the others
FORMAT = re.compile(r'%[0-9.\-+#]*[a-zA-Z%]')
HEAD = ('# The middle column is the game\'s own text: this file is for you only, never share it. Write your text in\n'
        '# the third column and leave the first two as they are. tools/translation.py export makes the pack to share.\n')


def valid_id(name):
    return re.fullmatch(r'[A-Za-z0-9_-]([A-Za-z0-9._-]{0,38}[A-Za-z0-9_-])?', name) is not None


# ------------------------------------------------------------------------------------------------ the game's texts
def simple_text(d):
    """(key, text) of a SimpleText.dat: {u32 id, u32 length, key, u32 length, text}, little-endian, Latin-1."""
    o, out = 0, []
    while o < len(d):
        if o + 8 > len(d):
            raise ValueError('cut short')
        n = struct.unpack_from('<I', d, o + 4)[0]
        o += 8
        if o + n + 4 > len(d):
            raise ValueError('a key ends outside the file')
        key = d[o:o + n].decode('latin1')
        m = struct.unpack_from('<I', d, o + n)[0]
        o += n + 4
        if o + m > len(d):
            raise ValueError('a text ends outside the file')
        out.append((key, d[o:o + m].decode('latin1')))
        o += m
    return out


def menu_texts(psarc, language):
    rows, low = {}, set()
    ls = os.path.join(ROOT, 'tools', 'psarc_ls.py')
    with tempfile.TemporaryDirectory() as tmp:
        got = subprocess.run([sys.executable, ls, psarc, tmp, f'Localized/{language}/'], check=True, capture_output=True, text=True)
        tables = {os.path.basename(os.path.dirname(p)): p for p in got.stdout.splitlines()
                  if os.path.basename(p).lower() == 'simpletext.dat'}
        for table in sorted(tables, key=lambda t: (t in LAST, t.lower())):
            with open(tables[table], 'rb') as f:
                for key, text in simple_text(f.read()):
                    name = f'${table}.{key}'
                    # the game keeps the first of two keys that differ in case only; a text of control letters is a picture
                    if not text.strip() or name.lower() in low or re.search(r'[\x00-\x1f\x7f-\x9f]', name + text):
                        continue
                    low.add(name.lower())
                    rows[name] = text
    return rows


def trophy_texts(trp, sfm):
    with open(trp, 'rb') as f:
        files = rl_list.trp_files(f.read())
    files['TROP.SFM'] = files.get(sfm, files.get('TROP.SFM', ''))
    rows = {}
    for i, (_, name, detail) in rl_list.trophies(files).items():
        rows[f'trophy.{i:02d}.name'], rows[f'trophy.{i:02d}.detail'] = name, detail
    return rows


def page_texts():
    """The port's own texts: {name: (English, {language code: its column in ui_text.tsv})}"""
    codes, body, _ = ui_text.load(ui_text.TSV.read_text(encoding='utf-8'))
    return {'@' + r[0]: (r[0], dict(zip(codes[1:], r[1:], strict=True))) for r in body}


def originals(psarc, trp, base):
    game, sfm = BASES[base]
    rows = {n: en for n, (en, _) in page_texts().items()}
    if os.path.isfile(trp):
        rows.update(trophy_texts(trp, sfm))
    else:
        print(f'translation: no {trp}: the trophies are left out (--trp)')
    lines = subtitle_export.export(psarc, game)
    if not lines:
        sys.exit(f'translation: {psarc} has no {game} texts')
    # two characters of a language's own lines are never tabs or line ends (subtitle_export refuses them)
    rows.update(sorted(lines.items(), key=lambda r: natural(r[0])))
    rows.update(menu_texts(psarc, game))
    return rows


def natural(s):
    return [int(p) if p.isdigit() else p.lower() for p in re.split(r'(\d+)', s)]


# --------------------------------------------------------------------------------------------------- the files
def read_rows(path, columns):
    """The rows of a table as (line number, cells), cells filled up to `columns`; and what is wrong with it."""
    with open(path, encoding='utf-8-sig', newline='') as f:
        text = f.read()
    rows, bad = [], []
    for n, line in enumerate(text.replace('\r\n', '\n').split('\n'), 1):
        if not line or line[0] == '#':
            continue
        cells = line.split('\t')
        if len(cells) > columns or not cells[0]:
            bad.append(f'line {n}: {len(cells)} columns, want {columns}')
            continue
        rows.append((n, cells + [''] * (columns - len(cells))))
    return rows, bad


def read_ini(path):
    ini = {}
    with open(path, encoding='utf-8-sig') as f:
        for line in f:
            key, eq, value = line.partition('=')
            if eq and key.strip()[:1] not in ('#', ';', '['):
                ini[key.strip().lower()] = value.strip()
    return ini


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + '.new', 'w', encoding='utf-8', newline='\n') as f:
        f.write(text)
    os.replace(path + '.new', path)


# --------------------------------------------------------------------------------------------------- the checks
def group(name):
    if name[0] == '@':
        return "the port's pages"
    if name[0] == '$':
        table = name[1:].split('.')[0]
        return f'{table} (menus)' if table in LAST else 'menus'
    return 'trophies' if name.lower().startswith('trophy.') else 'spoken lines'


def tags(text):
    """The <...> codes that carry a button or a value, in any order: a translation may move them and break its lines
    (<line>) where it likes."""
    return sorted(t for t in re.findall(r'<[^>]*>', text) if not re.match(r'<\s*line\b', t))


def problems(name, original, text):
    """(errors, warnings) of one translated text; original is None when it is not known."""
    err, warn = [], []
    kind = group(name)
    if re.search(r'[\x00-\x1f\x7f]', text):
        err.append('a control character')
    if name[0] == '@':
        if re.search(r'[;|$<>]', text):
            err.append('one of ; | $ < >, which the page reads as its own')
    elif name[0] == '$':
        depth_ok = re.fullmatch(r'[^<>]*(<[^<>]*>[^<]*)*', re.sub(r'^[^<]*', '', text)) is not None
        if not depth_ok:
            err.append('a "<" that is not closed')
        if original is not None and FORMAT.findall(original) != FORMAT.findall(text):
            err.append(f'its % codes must be {" ".join(FORMAT.findall(original)) or "none"}, in that order')
        if original is not None and depth_ok and tags(original) != tags(text):
            warn.append(f'its <...> codes differ from the original\'s: {" ".join(tags(original)) or "none"}')
    size, most, cut = len(text), LINE_MAX, LINE_CUT
    if name[0] == '$':
        most, cut = MENU_MAX, MENU_CUT
    if kind == 'spoken lines' and len(name.encode()) > NAME_CUT:
        err.append('the name is too long to be a line of the game')
    if kind == 'spoken lines' or name[0] == '$':
        if size > cut:
            err.append(f'{size} letters, the port takes {cut}')
        elif size > most:
            warn.append(f'{size} letters, the game\'s longest has {most}')
    return err, warn


def fill(rows):
    """Empty translations whose original has one translation elsewhere: {name: text}. The game says many lines with
    several voices, each under a name of its own. Only among texts of one kind: a trophy named "General" is not the
    "General" someone calls out."""
    def key(name, original):
        return group(name).split(' (')[-1].rstrip(')'), original
    known = {}
    for name, (original, text) in rows.items():
        if original and text:
            known.setdefault(key(name, original), set()).add(text)
    return {n: next(iter(known[key(n, o)])) for n, (o, t) in rows.items()
            if o and not t and len(known.get(key(n, o), ())) == 1}


class Pack:
    """A pack's folder: its working table, or the exported one."""
    def __init__(self, folder, psarc=None, trp=TRP):
        self.folder, self.id = folder, os.path.basename(os.path.normpath(folder))
        self.errors, self.warnings, self.rows = [], [], {}
        ini = os.path.join(folder, 'pack.ini')
        work, exported = os.path.join(folder, 'work.tsv'), os.path.join(folder, 'text.tsv')
        if not os.path.isfile(ini) or not (os.path.isfile(work) or os.path.isfile(exported)):
            sys.exit(f'translation: {folder} is no pack (pack.ini with work.tsv or text.tsv): make it with "new"')
        self.ini = read_ini(ini)
        self.base = self.ini.get('base', 'en').lower()
        if not valid_id(self.id):
            self.errors.append(f'the folder name {self.id!r}: only letters without accents, digits, - _ and . (at most 40)')
        if self.base not in BASES:
            self.errors.append(f'pack.ini: base = {self.base} is not one of {", ".join(BASES)}')
        name = self.ini.get('name', '')
        if not name or re.search(r'[;|$<>]', name) or lacks(name):
            self.warnings.append('pack.ini: the menu cannot show this name, it shows the folder\'s')
        self.has_originals = os.path.isfile(work)
        if self.has_originals:
            table, bad = read_rows(work, 3)
            rows = [(n, c[0], c[1], c[2]) for n, c in table]
        else:
            table, bad = read_rows(exported, 2)
            known = originals(psarc, trp, self.base) if psarc and self.base in BASES else {}
            self.has_originals = bool(known)
            low = {k.lower(): v for k, v in known.items() if k[0] != '@'}
            rows = [(n, c[0], known.get(c[0], low.get(c[0].lower())), c[1]) for n, c in table]
            seen = {r[1].lower() if r[1][0] != '@' else r[1] for r in rows}
            rows += [(0, k, v, '') for k, v in known.items() if (k.lower() if k[0] != '@' else k) not in seen]
        self.errors += bad
        for n, key, original, text in rows:
            same = next((k for k in (key,) if k in self.rows), None)
            if same:
                self.warnings.append(f'line {n}: {key} is there twice, the last one counts')
            self.rows[key] = (original, text.strip(' ') if text.strip() else '')
        self.filled = fill(self.rows)

    def check(self):
        missing, total, lack = {}, {}, {}
        pages = page_texts()
        code = self.ini.get('code', self.id).lower()
        for name, (original, text) in self.rows.items():
            where = group(name)
            text = text or self.filled.get(name, '')
            total[where] = total.get(where, 0) + 1
            if name[0] == '@' and name not in pages:
                self.warnings.append(f'{name}: the port has no such text')
            elif self.has_originals and original is None:
                self.warnings.append(f'{name}: your copy of the game has no such text')
            if not text:
                if not (name[0] == '@' and pages.get(name, ('', {}))[1].get(code)):
                    missing[where] = missing.get(where, 0) + 1
                continue
            err, warn = problems(name, original, text)
            self.errors += [f'{name}: {e}' for e in err]
            self.warnings += [f'{name}: {w}' for w in warn]
            for c in lacks(text):
                lack[c] = lack.get(c, 0) + 1
        return missing, total, lack

    def report(self):
        missing, total, lack = self.check()
        for w in self.warnings:
            print(f'warning: {w}')
        for e in self.errors:
            print(f'ERROR: {e}')
        for where, n in total.items():
            print(f'{where}: {n - missing.get(where, 0)} of {n} translated')
        if not self.has_originals:
            print('Without the originals (--game) the missing texts and the codes in them are not checked.')
        if self.filled:
            print(f'{len(self.filled)} empty texts are the same in the original as one you translated: they get that translation')
        if lack:
            print(f'The game cannot show {" ".join(sorted(lack))} ({sum(lack.values())} letters): each shows as "?"')
        print(f'{len(self.errors)} errors, {len(self.warnings)} warnings')
        return not self.errors


# --------------------------------------------------------------------------------------------------- the commands
def folder_of(name):
    return name if os.path.isdir(name) or os.sep in name or '/' in name else os.path.join(WORK, name)


def new(a):
    folder = folder_of(a.id)
    name = os.path.basename(os.path.normpath(folder))
    if not valid_id(name):
        sys.exit(f'translation: {name!r}: only letters without accents, digits, - _ and . (at most 40)')
    ini_path, path = os.path.join(folder, 'pack.ini'), os.path.join(folder, 'work.tsv')
    ini = read_ini(ini_path) if os.path.isfile(ini_path) else {}
    base = (a.base or ini.get('base', 'en')).lower()
    if base not in BASES:
        sys.exit(f'translation: --base {base} is not one of {", ".join(BASES)}')
    if not os.path.isfile(a.game):
        sys.exit(f'translation: no {a.game}: give your data_ps3.psarc with --game')
    done = {}
    for source, columns in ((a.source, 2), (path, 3)):
        if source and os.path.isfile(source):
            rows, bad = read_rows(source, columns)
            if bad:
                sys.exit(f'translation: {source}: {bad[0]}: nothing was written')
            done.update({c[0]: c[-1] for _, c in rows if c[-1].strip()})
        elif source and source == a.source:
            sys.exit(f'translation: no {source}')
    rows = originals(a.game, a.trp, base)
    low = {k.lower(): k for k in rows if k[0] != '@'}
    done = {k if k in rows else low.get(k.lower(), k): v for k, v in done.items()}
    body = [f'{k}\t{v}\t{done.pop(k, "")}\n' for k, v in rows.items()]
    if done:   # never lose a translation: the game or the port has no such text (any more)
        body.append('# your copy of the game has no text with these names\n')
        body += [f'{k}\t\t{v}\n' for k, v in done.items()]
    ini = {'name': a.name or ini.get('name', name), 'code': a.code or ini.get('code', name.lower()), 'base': base,
           'authors': ini.get('authors', ''), 'version': ini.get('version', '0.1')}
    write(ini_path, ''.join(f'{k} = {v}\n' for k, v in ini.items()))
    write(path, HEAD + ''.join(body))
    print(f'{path}: {len(rows)} texts, {len(body) - sum(b.split(chr(9))[-1] == chr(10) for b in body) - bool(done)} translated')
    print('It holds the game\'s own texts: keep it for yourself. Share only what "export" writes.')


def check(a):
    psarc = a.game or (PSARC if os.path.isfile(PSARC) else None)
    sys.exit(0 if Pack(folder_of(a.id), psarc, a.trp).report() else 1)


def export(a):
    pack = Pack(folder_of(a.id))
    if not pack.report():
        sys.exit('translation: nothing was written: correct the errors first')
    rows = []
    for name, (original, text) in pack.rows.items():
        text = text or pack.filled.get(name, '')
        if text and text != original:   # what stays as it is says nothing and would be the game's own text
            rows.append(f'{name}\t{text}\n')
    out = os.path.join(a.out, pack.id)
    if os.path.realpath(out) == os.path.realpath(pack.folder):
        sys.exit('translation: --out is the pack\'s own folder')
    write(os.path.join(out, 'pack.ini'), ''.join(f'{k} = {v}\n' for k, v in pack.ini.items()))
    write(os.path.join(out, 'text.tsv'), ''.join(rows))
    print(f'{out}: {len(rows)} texts, none of the originals')


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='command', required=True)
    p = sub.add_parser('new')
    p.add_argument('id')
    p.add_argument('--name')
    p.add_argument('--code')
    p.add_argument('--base')
    p.add_argument('--game', default=PSARC)
    p.add_argument('--trp', default=TRP)
    p.add_argument('--from', dest='source')
    p.set_defaults(run=new)
    p = sub.add_parser('check')
    p.add_argument('id')
    p.add_argument('--game')
    p.add_argument('--trp', default=TRP)
    p.set_defaults(run=check)
    p = sub.add_parser('export')
    p.add_argument('id')
    p.add_argument('--out', default=OUT)
    p.set_defaults(run=export)
    a = ap.parse_args(argv)
    try:
        a.run(a)
    except (OSError, ValueError, subprocess.CalledProcessError) as e:
        sys.exit(f'translation: {e}')


if __name__ == '__main__':
    main()
