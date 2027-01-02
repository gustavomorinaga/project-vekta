#!/usr/bin/env python3
"""tools/subtitle_export.py on a made-up archive: a lump with each AITalkState class, another class before it, a class
with the extra stream pair, two languages. The exported file is read back through port/kz1hd/subtitle_pack.h, as the
game reads it, and the archive through port/kz1hd/game_archive.h, which must find the same lines. Damaged archives
and lumps must be refused without a read outside them (address sanitizer). port/kz1hd/languages.cpp must find the
archive in the VFS with the saves' folder as the working folder, as the Windows setup's installs run. No game data."""
import os
import random
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import subtitle_export  # noqa: E402

BLOCK = 65536


def u32(*v):
    return struct.pack('>%dI' % len(v), *v)


def pad(b, n):
    return b + bytes(-len(b) % n)


def core(groups):
    """A .core file: groups of (class, properties, objects as lists of values, guid, stream, extra pair). A property
    ending in ? is a BOOL (one byte), the rest are 4-aligned words; an object starts with its list's length."""
    strings = ['']

    def s(v):
        if v not in strings:
            strings.append(v)
        return strings.index(v)

    body = []
    for cls, props, objects, guid, stream, extra in groups:
        head = u32(s(cls), len(objects), 1, len(props))
        for p in props:
            head += u32(s(p.rstrip('?'))) + (b'BOOL' if p[-1] == '?' else b'\xd3TR ') + u32(0xFFFFFFFF, 0x1C)
        head += u32(guid, stream)
        data = []
        for o in objects:
            words = u32(1) if cls.startswith('AITalkState') else b''
            for p, v in zip(props, o, strict=True):
                if p[-1] == '?':
                    words += bytes([v])
                else:
                    words = pad(words, 4) + u32(s(v) if isinstance(v, str) else v)
            words = pad(words, 4)
            head += u32(len(words), 0) + bytes(16 * guid) + u32(0, 0) * stream + u32(0, 0) * extra
            data.append(words)
        body.append((head, data))
    block = u32(len(strings))
    for v in strings:
        raw = v.encode('latin1')
        block += pad(u32(len(raw)) + raw, 4)
    out = subtitle_export.MAGIC + b'\x05\0\0\0' + u32(len(block)) + block
    for head, data in body:
        # the header is padded so that the objects start 16-aligned
        head += bytes(-(len(out) + 4 + len(head)) % 16)
        out += u32(len(head)) + head
        for d in data:
            out = pad(pad(out, 16) + d, 16)
    return out + u32(0xFFFFFFFF)


def psarc(files):
    names = '\n'.join(files).encode()
    entries, blocks, data = [], [], b''
    for raw in [names, *files.values()]:
        entries.append((len(blocks), len(raw), len(data)))
        for i in range(0, len(raw), BLOCK):
            z = zlib.compress(raw[i:i + BLOCK])
            blocks.append(len(z))
            data += z
    toc = 32 + 30 * len(entries) + 2 * len(blocks)
    head = struct.pack('>4sI4sIIIII', b'PSAR', 0x10004, b'zlib', toc, 30, len(entries), BLOCK, 0)
    for first, size, at in entries:
        head += bytes(16) + u32(first) + size.to_bytes(5, 'big') + (toc + at).to_bytes(5, 'big')
    return head + struct.pack('>%dH' % len(blocks), *blocks) + data


def lump(t1, t2, t3):
    # the property order differs between the classes, and BOOLs pack, as in the game
    return core([
        ('SoundResource', ['General.Name', 'Sound.Filename'], [['SENTENCE1', 'a'], ['SENTENCE2', 'b']], 1, 1, 0),
        ('WeaponPickupResource', ['General.Name'], [['w1'], ['w2'], ['w3'], ['w4']], 1, 1, 1),
        ('AITalkStateImmediate', ['General.Name is identifier?', 'General.Parent', 'General.Name',
                                  'General.Linear storage?', 'General.No streaming?', 'General.Priority',
                                  'General.Subtitle', 'General.ShowSubtitles?', 'General.Soundname'],
         [[1, 0, '01_a_1', 0, 0, 0x3F800000, t1, 1, 'SENTENCE1'], [1, 0, '01_b_2', 0, 1, 0, t2, 1, 'SENTENCE2'],
          [1, 0, '01_silent', 0, 0, 0, '', 1, 'SENTENCE2']], 0, 0, 0),
        ('AITalkStateWaitForLine', ['General.Name is identifier?', 'General.Linear storage?', 'General.Name',
                                    'General.No streaming?', 'General.Parent', 'General.Subtitle'],
         [[1, 0, '01_c_3', 0, 0, t3]], 1, 0, 0),
        ('RadioMessage', ['General.Name', 'General.No streaming?', 'General.Parent', 'General.Name is identifier?',
                          'General.Linear storage?', 'CoreTextFilename', 'General.ShowSubtitles?', 'General.Subtitle',
                          'General.Soundname', 'General.Next State'],
         [['01_radio_1', 0, 0, 1, 0, '', 1, t2 + t3, 'SENTENCE1', 0]], 0, 0, 0)])


def main():
    lumps = 'LocalCache.PS3/Lumps/Custom.'
    files = {
        lumps + 'English.Story.Level_1_1.core': lump('Move!', 'Get down', 'Wait'),
        lumps + 'French.Story.Level_1_1.core': lump('Avancez !', '\xc0 terre', 'Attendez, \xe7a va'),
        lumps + 'French.Story.Level_1_1.CoreStream': bytes(64),
        lumps + 'French.Cutscenes.core': core([
            ('AITalkStateImmediate', ['General.Name', 'General.Subtitle'], [['01_intro_1', 'Un|deux']], 0, 0, 0)]),
    }
    with tempfile.TemporaryDirectory() as tmp:
        arc, tsv, exe = (os.path.join(tmp, n) for n in ('a.psarc', 'fr.tsv', 't'))
        with open(arc, 'wb') as f:
            f.write(psarc(files))
        tool = [sys.executable, os.path.join(ROOT, 'tools', 'subtitle_export.py'), arc]
        subprocess.run([*tool, 'French', tsv], check=True)
        subprocess.run([os.environ.get('CC', 'cc'), '-std=c99', '-I', os.path.join(ROOT, 'port', 'kz1hd'),
                        os.path.join(ROOT, 'tools', 'tests', 'test_subtitle_pack.c'), '-o', exe], check=True)
        got = subprocess.run([exe, tsv, '01_a_1', '01_b_2', '01_c_3', '01_intro_1', '01_silent', 'w1', '01_radio_1'], check=True,
                             capture_output=True).stdout.decode('latin1').splitlines()
        want = ['5 0 0 0', 'Avancez !', '\xc0 terre', 'Attendez, \xe7a va', 'Un|deux', '(none)', '(none)',
                '\xc0 terreAttendez, \xe7a va']
        assert got == want, got
        bad = subprocess.run([*tool, 'Klingon', tsv], capture_output=True, text=True)
        assert bad.returncode and 'no Custom.Klingon.*' in bad.stderr, bad

        ga = os.path.join(tmp, 'ga')
        subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++17', '-O1', '-g', '-Wall', '-Werror',
                        '-fsanitize=address,undefined', '-fno-sanitize-recover=all',
                        '-I', os.path.join(ROOT, 'port', 'kz1hd'),
                        os.path.join(ROOT, 'tools', 'tests', 'test_game_archive.cpp'), '-o', ga, '-lz'], check=True)

        def read(*args):
            r = subprocess.run([ga, *args], capture_output=True, timeout=60)
            assert r.returncode == 0, r.stderr.decode()
            return r.stdout.decode('latin1').splitlines()

        with open(tsv, encoding='utf-8') as f:
            lines = [v for v in f.read().splitlines() if v[0] != '#']
        got = read(arc, 'French')
        assert got[-1] == 'ok' and sorted(got[:-1]) == lines, got
        assert read(arc, 'Klingon') == ['ok']
        # the game's folder and the folder it runs from apart (launch.py data_dir)
        usr, saves, run = (os.path.join(tmp, n) for n in ('vfs/PS3_GAME/USRDIR', 'saves', 'run'))
        os.makedirs(usr)
        os.makedirs(saves)
        with open(os.path.join(usr, 'data_ps3.psarc'), 'wb') as f:
            f.write(psarc({**files, 'Localized/French/FrontEnd/SimpleText.dat': b'-',
                           lumps + 'German.Cutscenes.core': files[lumps + 'French.Cutscenes.core']}))
        port = os.path.join(ROOT, 'port', 'kz1hd')
        subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++17', '-O1', '-Wall', '-Werror', '-I', port,
                        os.path.join(ROOT, 'tools', 'tests', 'test_languages_run.cpp'),
                        os.path.join(port, 'languages.cpp'), '-o', run, '-lz'], check=True)
        env = {k: v for k, v in os.environ.items() if k not in ('KZ_VOICE_LANGUAGE', 'KZ_SUBTITLE_LANGUAGE')}
        got = subprocess.run([run, os.path.join(tmp, 'vfs'), 'French', 'German', 'Spanish'], cwd=saves, env=env, check=True,
                             capture_output=True, text=True, timeout=60).stdout.splitlines()
        size = sum(len(v.encode()) + 1 for v in lines)
        assert got == [f'French 1 1 {size} French', f'German 0 1 {len("01_intro_1 Un|deux ")} German',
                       'Spanish 0 0 0 '], got
        # damage: every cut of a lump, then random bytes of a lump and of the archive
        rng, broken = random.Random(1), os.path.join(tmp, 'broken')
        lump_, whole = files[lumps + 'French.Story.Level_1_1.core'], psarc(files)

        def damaged(data, *args):
            with open(broken, 'wb') as f:
                f.write(data)
            return read(*args)[-1]
        for n in range(0, len(lump_), 13):
            assert damaged(lump_[:n], '--core', broken) == 'bad', n
        for _ in range(150):
            for data, args in ((lump_, ('--core', broken)), (whole, (broken, 'French'))):
                d = bytearray(data)
                for _ in range(3):
                    d[rng.randrange(len(d))] = rng.choice((0, 1, 0x7F, 0xFF, rng.randrange(256)))
                damaged(bytes(d), *args)
    print('subtitle export: all good')


if __name__ == '__main__':
    main()
