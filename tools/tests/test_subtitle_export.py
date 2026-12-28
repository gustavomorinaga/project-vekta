#!/usr/bin/env python3
"""tools/subtitle_export.py on a made-up archive: a lump with each AITalkState class, another class before it, a class
with the extra stream pair, two languages. The exported file is read back through port/kz1hd/subtitle_pack.h, as the
game reads it. No game data."""
import os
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
            words = u32(1)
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
         [[1, 0, '01_c_3', 0, 0, t3]], 1, 0, 0)])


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
        got = subprocess.run([exe, tsv, '01_a_1', '01_b_2', '01_c_3', '01_intro_1', '01_silent', 'w1'], check=True,
                             capture_output=True).stdout.decode('latin1').splitlines()
        want = ['4 0 0 0', 'Avancez !', '\xc0 terre', 'Attendez, \xe7a va', 'Un|deux', '(none)', '(none)']
        assert got == want, got
        bad = subprocess.run([*tool, 'Klingon', tsv], capture_output=True, text=True)
        assert bad.returncode and 'no Custom.Klingon.*' in bad.stderr, bad
    print('subtitle export: all good')


if __name__ == '__main__':
    main()
