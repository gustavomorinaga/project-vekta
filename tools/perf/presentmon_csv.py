#!/usr/bin/env python3
"""A PresentMon CSV as a frames file for tools/perf/frametimes.py (Windows frame times from outside the game).

  presentmon_csv.py <capture.csv> [-o <frames.txt>] [--app <exe>] [--displayed]

Writes the present intervals of one swap chain, in ms, one per line after a "# presentmon <app> <pid> <swap chain>"
line: the format KZ_PERF_OUT writes (port/kz1hd/perf.cpp), to stdout or appended to -o. The swap chain is the one
with the most frames, of --app (the Application column, any case) if given; the others are listed on stderr.

The interval is the column PresentMon names for the time between this Present() and the previous one:
MsBetweenPresents (PresentMon 2.4 and later, checked against 2.6.1's README), FrameTime (2.0 to 2.3, checked against
2.3.0's) or msBetweenPresents (1.x and --v1_metrics, checked against 1.9.2's). --displayed takes the time between
displayed frames instead (MsBetweenDisplayChange, or msBetweenDisplayChange in 1.x; 2.0 to 2.3 have no such column).
Rows whose value is not a number (NA) are left out. Recipe: docs/dev/measuring.md.
"""
import argparse
import csv
import sys

PRESENTS = ('MsBetweenPresents', 'FrameTime', 'msBetweenPresents')
DISPLAYED = ('MsBetweenDisplayChange', 'msBetweenDisplayChange')


def convert(f, app=None, displayed=False):
    """(tag, intervals in ms, notes) of the busiest swap chain in an open CSV"""
    r = csv.DictReader(f)
    names = r.fieldnames or []
    wanted = DISPLAYED if displayed else PRESENTS
    col = next((c for c in wanted if c in names), None)
    if col is None:
        raise ValueError('no %s column in the CSV (its columns: %s)' % (' or '.join(wanted), ', '.join(names)))
    chains = {}
    for row in r:
        if app and row.get('Application', '').lower() != app.lower():
            continue
        try:
            v = float(row[col])
        except (TypeError, ValueError):
            continue
        key = (row.get('Application', '?'), row.get('ProcessID', '?'), row.get('SwapChainAddress', '?'))
        chains.setdefault(key, []).append(v)
    if not chains:
        raise ValueError('no frames%s' % (' of %s' % app if app else ''))
    best = max(chains, key=lambda k: len(chains[k]))
    notes = ['left out: %s %s %s, %d frames' % (k + (len(v),)) for k, v in chains.items() if k != best]
    return 'presentmon %s %s %s %s' % (best + (col,)), chains[best], notes


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('csv')
    ap.add_argument('-o', '--out')
    ap.add_argument('--app')
    ap.add_argument('--displayed', action='store_true')
    a = ap.parse_args()
    try:
        with open(a.csv, newline='', encoding='utf-8-sig') as f:
            tag, t, notes = convert(f, a.app, a.displayed)
    except (OSError, ValueError) as e:
        print('presentmon_csv: %s' % e, file=sys.stderr)
        sys.exit(1)
    for n in notes:
        print('presentmon_csv: ' + n, file=sys.stderr)
    out = open(a.out, 'a') if a.out else sys.stdout
    out.write('# %s\n' % tag)
    out.writelines('%.3f\n' % x for x in t)
    if a.out:
        out.close()
        print('presentmon_csv: %d intervals to %s' % (len(t), a.out), file=sys.stderr)


if __name__ == '__main__':
    main()
