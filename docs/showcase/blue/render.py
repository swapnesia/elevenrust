"""Regenerate the three README charts from the archived samples (Python 3.11+)."""
from pathlib import Path
from statistics import median
import html
import json
from decimal import Decimal, ROUND_HALF_UP
out = Path(__file__).resolve().parent
base = out.parent
blue = '#4999ff'
sky = '#8bc8ff'
muted = '#a2aec1'
white = '#edf3ff'
black = '#080b10'

def start(h, title):
    global svg
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="{h}" viewBox="0 0 1080 {h}" role="img" aria-label="{title}"><title>{title}</title>', f'<path fill="{black}" d="M0 0h1080v{h}H0z"/>']

def txt(x, y, s, sz=23, c=white, b=400, a='start', mono=True):
    font = "'Liberation Mono', monospace" if mono else 'Arial, Helvetica, sans-serif'
    svg.append(f'<text x="{x}" y="{y}" fill="{c}" font-family="{font}" font-size="{sz}" font-weight="{b}" text-anchor="{a}">{html.escape(s)}</text>')

def box(x, y, w, h, c):
    svg.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{c}"/>')

def end(name):
    (out / (name + '.svg')).write_text('\n'.join(svg + ['</svg>', '']))
bench = base / 'benchmarks'
data = json.loads((bench / 'timings.json').read_text())
native = json.loads((bench / 'windows.json').read_text())
search = json.loads((base / 'search/samples.json').read_text())

def values(app, mem=False):
    vs = {k: median((row[int(mem)] for row in d)) for k, d in data[app].items() if k != 'Previous'}
    if app in native:
        vs['Windows'] = median(native[app])
    if mem:
        vs = {k: v / 2 ** 20 for k, v in vs.items()}
    return vs

def board(name, title, rows, unit, n, caption):
    start(132 + len(rows) * 187, title)
    box(0, 0, 1080, 3, blue)
    txt(36, 54, title, 34, white, 700, 'start', False)
    txt(1044, 52, 'LOWER IS BETTER', 20, sky, 400, 'end')
    svg.append('<defs><pattern id="ticks" width="7" height="14" patternUnits="userSpaceOnUse"><rect width="1.7" height="14" fill="#080b10"/></pattern></defs>')
    for i, (label, v) in enumerate(rows):
        assert set(v) == {'ElevenRust', 'WinRust', 'Windows'}
        y = 80 + i * 187
        box(36, y, 1008, 1, '#2a3442')
        txt(36, y + 37, label, 25, white, 700)
        txt(1044, y + 37, f"{100 * (1 - v['ElevenRust'] / v['Windows']):.1f}% less vs Windows", 21, sky, 400, 'end')
        for j, (k, x) in enumerate(sorted(v.items(), key=lambda e: e[1])):
            y1 = y + 74 + j * 37
            c = {'ElevenRust': blue, 'WinRust': '#a4c7e3', 'Windows': '#778094'}[k]
            txt(36, y1, '0' + str(j + 1), 19, muted)
            txt(87, y1, k, 23, sky if j == 0 else white, 700 if j == 0 else 400)
            w = round(568 * x / max(v.values()), 2)
            box(272, y1 - 14, 568, 14, '#1b232e')
            box(272, y1 - 14, w, 14, c)
            box(272, y1 - 14, 568, 14, 'url(#ticks)')
            txt(1044, y1, f"{Decimal(str(x)).quantize(Decimal('0.01'), rounding=ROUND_HALF_UP):.{n}f} {unit}", 24, sky if j == 0 else white, 700 if j == 0 else 400, 'end')
    txt(36, 107 + len(rows) * 187, caption, 19, muted)
    end(name)
board('launch', 'Time to a responsive window', [(a, values(a)) for a in ['Calculator', 'Notepad', 'Open file']], 'ms', 2, '7 runs per entry   /   Median   /   Windows app activation differs from Rust.')
board('memory', 'Private memory per process', [('Photo Viewer  /  4K PNG', values('Photo Viewer', True)), ('Open file  /  includes host', values('Open file', True))], 'MiB', 2, '7 runs per entry   /   Median   /   Measured 1 s after the window responded.')
v = {k: median(d['repeat']) / 1000000.0 for k, d in search.items()}
v['Windows'] = median(sum([d['windows'] for d in search.values()], [])) / 1000000.0
start(350, 'Repeat search for *.pdf across 8,192 files')
box(0, 0, 1080, 3, blue)
txt(36, 53, 'Repeat filename search', 34, white, 700, 'start', False)
txt(1044, 52, 'WARM INDEX   /   MEDIAN', 20, sky, 400, 'end')
box(36, 80, 1008, 1, '#2a3442')
txt(40, 132, '>  *.pdf', 32, sky, 700)
txt(1040, 130, '64 matches  /  8,192 files', 24, white, 400, 'end')
for i, (name, value) in enumerate(sorted(v.items(), key=lambda a: a[1])):
    x = 40 + 343 * i
    if i:
        box(x - 24, 172, 1, 92, '#343e4a')
    col = sky if i == 0 else white
    txt(x, 192, f'0{i + 1}  ' + {'Windows': 'Win32 scan'}.get(name, name), 24, col, 700)
    txt(x, 250, f'{value:.4f}', 45, col, 700)
    txt(x + 184, 250, 'ms', 23, muted)
box(36, 286, 1008, 1, '#2a3442')
txt(40, 325, 'Windows: directory enumeration, not the indexed Windows Search service.', 20, muted)
end('search')
