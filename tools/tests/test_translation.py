#!/usr/bin/env python3
"""tools/translation.py on a made-up game: new, check and export, a second "new" that keeps the work, a pack without
its originals, the errors that stop an export; and the exported pack read as the port does (text_pack.h). No game data."""
import os
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path[:0] = [os.path.join(ROOT, 'tools'), os.path.join(ROOT, 'tools', 'tests')]
import translation  # noqa: E402
from test_subtitle_export import lump, psarc  # noqa: E402


def simple(*rows):
    out = b''
    for i, (key, text) in enumerate(rows):
        k, t = key.encode('latin1'), text.encode('latin1')
        out += struct.pack('<II', i, len(k)) + k + struct.pack('<I', len(t)) + t
    return out


def trp(files):
    head = struct.pack('>IIQII', 0xDCA24D00, 1, 0, len(files), 0x40).ljust(0x40, b'\0')
    at, table, body = 0x40 + 0x40 * len(files), b'', b''
    for name, d in files.items():
        table += (name.encode().ljust(0x20, b'\0') + struct.pack('>QQ', at + len(body), len(d))).ljust(0x40, b'\0')
        body += d
    return head + table + body


def main():
    menus = 'Localized/English/'
    game = {
        'LocalCache.PS3/Lumps/Custom.English.Story.Level_1_1.core': lump('Move!', 'Get down', 'Move!'),
        menus + 'PauseMenu/SimpleText.dat': simple(('Resume', 'Resume'), ('Quit', 'Quit'), ('quit', 'Second'), ('Empty', '')),
        menus + 'Online/SimpleText.dat': simple(('Kick', 'Kick %s after %i'), ('Glyphs', '\x01\x03')),
        menus + 'Tutorial/SimpleText.dat': simple(('Reload', 'Press <buttonimage function=reload><line>to reload')),
    }
    one = '<trophy id="000" ttype="P"/><trophy id="007" ttype="B"/>'
    names = ''.join(f'<trophy id="{i}"><name>Name {i} &amp; more</name><detail>Do {i}</detail></trophy>' for i in ('000', '007'))
    with tempfile.TemporaryDirectory() as tmp:
        arc, trophies, folder, out = (os.path.join(tmp, n) for n in ('a.psarc', 'T.TRP', 'work/pt-br', 'out'))
        with open(arc, 'wb') as f:
            f.write(psarc(game))
        with open(trophies, 'wb') as f:
            f.write(trp({'TROPCONF.SFM': one.encode(), 'TROP.SFM': names.encode()}))

        def run(*args, ok=True):
            r = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'translation.py'), *args], capture_output=True, text=True,
                               encoding='utf-8', env={**os.environ, 'PYTHONIOENCODING': 'utf-8'})
            assert (r.returncode == 0) == ok, (args, r.stdout, r.stderr)
            return r.stdout + r.stderr
        table = os.path.join(folder, 'work.tsv')

        def read(path=table):
            with open(path, encoding='utf-8') as f:
                return f.read()

        def put(old, new):
            text = read()
            assert text.count(old) == 1, (old, text.count(old))
            with open(table, 'w', encoding='utf-8', newline='\n') as f:
                f.write(text.replace(old, new))

        # a text is reused among texts of its kind only
        got = translation.fill({'01_a_1': ('General', 'Generale!'), '01_b_2': ('General', ''), 'trophy.07.name': ('General', ''),
                                '$Online.Kick': ('Kick', 'Fora'), '$PauseMenu.Kick': ('Kick', '')})
        assert got == {'01_b_2': 'Generale!', '$PauseMenu.Kick': 'Fora'}, got

        make = ('new', folder, '--game', arc, '--trp', trophies)
        run(*make, '--name', 'Português (Brasil)')
        text = read()
        for row in ('01_a_1\tMove!\t\n', '01_c_3\tMove!\t\n', '$PauseMenu.Resume\tResume\t\n', '$PauseMenu.Quit\tQuit\t\n',
                    '@Display Mode\tDisplay Mode\t\n', '@TROPHIES\tTROPHIES\t\n', 'trophy.07.name\tName 007 & more\t\n',
                    '$Online.Kick\tKick %s after %i\t\n'):
            assert row in text, row
        assert '.quit\t' not in text and 'Empty' not in text and 'Glyphs' not in text
        assert text.index('$Tutorial.') < text.index('$Online.')

        put('01_a_1\tMove!\t\n', '01_a_1\tMove!\tAndem, já!\n')
        put('$PauseMenu.Resume\tResume\t\n', '$PauseMenu.Resume\tResume\tContinuar\n')
        put('$PauseMenu.Quit\tQuit\t\n', '$PauseMenu.Quit\tQuit\tQuit\n')
        put('@Display Mode\tDisplay Mode\t\n', '@Display Mode\tDisplay Mode\tModo de tela\n')
        put('trophy.07.name\tName 007 & more\t\n', 'trophy.07.name\tName 007 & more\tSete\n')
        put('$Tutorial.Reload\tPress <buttonimage function=reload><line>to reload\t\n',
            '$Tutorial.Reload\tPress <buttonimage function=reload><line>to reload\tRecarregue: <buttonimage function=reload>\n')
        said = run('check', folder)
        assert 'spoken lines: 2 of 4 translated' in said and 'menus: 3 of 3 translated' in said, said
        assert '1 empty texts are the same' in said and '0 errors, 0 warnings' in said, said
        run(*make)   # again: nothing translated is lost
        assert '\tAndem, já!\n' in read() and '\tContinuar\n' in read() and 'name = Português (Brasil)' in read(os.path.join(folder, 'pack.ini'))

        run('export', folder, '--out', out)
        pack = os.path.join(out, 'pt-br')
        lines = read(os.path.join(pack, 'text.tsv')).splitlines()
        assert sorted(lines) == sorted(['@Display Mode\tModo de tela', 'trophy.07.name\tSete', '01_a_1\tAndem, já!', '01_c_3\tAndem, já!',
                                        '$PauseMenu.Resume\tContinuar', '$Tutorial.Reload\tRecarregue: <buttonimage function=reload>']), lines
        exe = os.path.join(tmp, 't')
        subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++17', '-I', os.path.join(ROOT, 'port', 'kz1hd'),
                        os.path.join(ROOT, 'tools', 'tests', 'test_text_pack.cpp'), '-o', exe], check=True)
        got = subprocess.run([exe, out], check=True, capture_output=True).stdout.decode()
        assert got == 'pt-br|Português (Brasil)|pt-br|en||0.1|2|2|2|0\n', got

        # the exported pack alone, and against the game
        assert 'are not checked' in run('check', pack) or os.path.isfile(translation.PSARC)
        said = run('check', pack, '--game', arc, '--trp', trophies)
        assert 'spoken lines: 2 of 4 translated' in said, said
        # a pack from elsewhere starts a new work table; a name the game lacks is kept
        with open(os.path.join(pack, 'text.tsv'), 'a', encoding='utf-8') as f:
            f.write('99_gone_1\tFica\n')
        other = os.path.join(tmp, 'work', 'other')
        run('new', other, '--game', arc, '--trp', trophies, '--from', os.path.join(pack, 'text.tsv'))
        assert '\tContinuar\n' in read(os.path.join(other, 'work.tsv')) and '99_gone_1\t\tFica\n' in read(os.path.join(other, 'work.tsv'))

        # what stops an export, and what only warns
        good = read()
        for old, bad, why in (('\tContinuar\n', '\tContinuar <b\n', 'not closed'), ('\tModo de tela\n', '\tModo; tela\n', 'its own'),
                              ('$Online.Kick\tKick %s after %i\t\n', '$Online.Kick\tKick %s after %i\tEm %i, %s\n', '%s %i, in that order'),
                              ('\tContinuar\n', '\tContinuar\tx\n', '4 columns')):
            put(old, bad)
            said = run('export', folder, '--out', os.path.join(tmp, 'no'), ok=False)
            assert why in said and not os.path.exists(os.path.join(tmp, 'no')), said
            with open(table, 'w', encoding='utf-8', newline='\n') as f:
                f.write(good)
        put('\tContinuar\n', '\tŻołć Ж ğ Ω\n')
        put('\tRecarregue: <buttonimage function=reload>\n', '\tRecarregue\n')
        said = run('check', folder)
        assert 'cannot show ğ Ω (2 letters)' in said and 'codes differ' in said, said
        run('new', os.path.join(tmp, 'x', 'a b'), '--game', arc, ok=False)

    # the same texts pass here and in the port (tp::fits; test_text_pack.cpp has these cases)
    for original, text, ok in (('Hi %s<line>', 'Oi<line> %s', True), ('Hi %s', 'Oi', False), ('Hi', 'Oi %s', False),
                               ('Hi %s %i', 'Oi %i %s', False), ('a', 'a <line', False), ('a', 'a <<b>', False), ('100%', '100% ', True),
                               ('a', 'a > b', True)):
        assert (not translation.problems('$T.k', original, text)[0]) == ok, (original, text)
    print('translation: all good')


if __name__ == '__main__':
    main()
