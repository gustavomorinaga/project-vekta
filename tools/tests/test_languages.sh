#!/usr/bin/env bash
# Builds and runs test_languages.cpp against port/kz1hd/languages.h and ui_text.h, and checks that the PC page's text
# table is up to date and that tools/ui_text.py refuses a bad one.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
"${CXX:-c++}" -std=c++17 -O1 -UNDEBUG -Wall -Werror -I "$ROOT/port/kz1hd" "$ROOT/tools/tests/test_languages.cpp" -o "$out/t"
timeout 60 "$out/t"
python3 "$ROOT/tools/ui_text.py" --check
python3 - "$ROOT" <<'PY'
import sys
sys.path.insert(0, sys.argv[1] + '/tools')
import ui_text
good = 'en\tfr\nDisplay Mode\tMode d\'affichage\nGlow\n'
codes, body, bad = ui_text.load(good)
assert not bad and body[1] == ['Glow', ''], (body, bad)
assert '"Mode d\'affichage"' in ui_text.header(codes, body) and '{ "Glow", "" }' in ui_text.header(codes, body)
assert r'"\303\2511"' in ui_text.header(['en'], [['\u00e91']])
for text, why in (('en\tfr\nGlow\ta;b\n', 'one of'), ('en\tfr\nGlow\t\u011f\n', 'cannot show'), ('en\nGlow\nGlow\n', 'already'),
                  ('en\nGlow\tx\n', 'cells'), ('fr\nGlow\n', 'first row'), ('en\tfr\nGlow\t x\n', 'space')):
    assert any(why in b for b in ui_text.load(text)[2]), (text, why)
assert ui_text.used('U("A") + UL("B;C") + UI_NAME("D") + FU("E")') == {'A', 'B', 'C', 'D'}
print('ui_text: refuses what the menu cannot show')
PY
