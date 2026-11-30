# Generates the Stepple icon drafts (A-D) and a preview sheet. Run: python3 make.py
BG = '<rect x="100" y="100" width="824" height="824" rx="186" fill="url(#{g})"/>'
DARK = '<linearGradient id="{id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a2c3a"/><stop offset="1" stop-color="#101117"/></linearGradient>'
DIM = "#353849"

def pad(x, y, s, fill, r=None):
    r = r if r is not None else s * 0.24
    return f'<rect x="{x}" y="{y}" width="{s}" height="{s}" rx="{r:.0f}" fill="{fill}"/>'

def icon_a():
    # 4x4 pad grid, lit pads climb like a staircase
    cols = ["#3bc9db", "#69db7c", "#ffd43b", "#ffa94d"]
    s, gap, x0, y0 = 126, 20, 230, 230
    out = [DARK.format(id="ga"), BG.format(g="ga")]
    for c in range(4):
        for r in range(4):
            lit = (3 - r) == c
            below = (3 - r) < c
            fill = cols[c] if lit else (DIM if below else "#23252f")
            out.append(pad(x0 + c * (s + gap), y0 + r * (s + gap), s, fill))
    return "".join(out)

def icon_b():
    # letter S spelled in sequencer pads
    rows = ["111", "100", "111", "001", "111"]
    cols = ["#3bc9db", "#74c0fc", "#b197fc", "#f783ac", "#ffa94d"]
    s, gap = 100, 16
    x0, y0 = 512 - (3 * s + 2 * gap) / 2, 230
    out = [DARK.format(id="gb"), BG.format(g="gb")]
    for r, row in enumerate(rows):
        for c, ch in enumerate(row):
            out.append(pad(x0 + c * (s + gap), y0 + r * (s + gap), s, cols[r] if ch == "1" else "#23252f"))
    return "".join(out)

def icon_c():
    # three white steps and a bouncing note on a bright background
    out = ['<linearGradient id="gc" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#3bc9db"/><stop offset="1" stop-color="#7950f2"/></linearGradient>', BG.format(g="gc")]
    w, gap, x0, bottom = 150, 30, 257, 780
    for i, h in enumerate([170, 310, 450]):
        out.append(f'<rect x="{x0 + i * (w + gap)}" y="{bottom - h}" width="{w}" height="{h}" rx="38" fill="#ffffff" fill-opacity="{0.55 + 0.225 * i}"/>')
    out.append('<circle cx="332" cy="470" r="58" fill="#ffd43b"/>')
    return "".join(out)

def icon_d():
    # one bold staircase line
    out = [DARK.format(id="gd"), BG.format(g="gd"),
           '<linearGradient id="gd2" gradientUnits="userSpaceOnUse" x1="240" y1="770" x2="780" y2="270"><stop offset="0" stop-color="#3bc9db"/><stop offset="1" stop-color="#f783ac"/></linearGradient>',
           '<path d="M250 760 H420 V590 H590 V420 H774" fill="none" stroke="url(#gd2)" stroke-width="96" stroke-linecap="round" stroke-linejoin="round"/>',
           '<circle cx="682" cy="282" r="50" fill="#ffd43b"/>']
    return "".join(out)

icons = {"a-pad-staircase": icon_a(), "b-pad-letter-s": icon_b(), "c-bright-steps": icon_c(), "d-stair-line": icon_d()}
labels = ["A  Pad staircase", "B  Letter S in pads", "C  Bright steps", "D  Stair line"]

for name, body in icons.items():
    open(f"{name}.svg", "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">{body}</svg>\n')

W, H = 2120, 2120
parts = [f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {W} {H}">',
         f'<rect width="{W}" height="{H}" fill="#e9eaf2"/><rect y="1060" width="{W}" height="1060" fill="#1c1d27"/>']
parts.append("<defs>" + "".join(f'<symbol id="i{i}" viewBox="0 0 1024 1024">{b}</symbol>' for i, b in enumerate(icons.values())) + "</defs>")
for band, ink in ((0, "#14151c"), (1060, "#e9eaf2")):
    for i in range(4):
        x = 40 + i * 520
        parts.append(f'<use xlink:href="#i{i}" href="#i{i}" x="{x}" y="{band + 60}" width="480" height="480"/>')
        parts.append(f'<text x="{x + 240}" y="{band + 620}" font-family="Helvetica, Arial, sans-serif" font-size="44" font-weight="600" text-anchor="middle" fill="{ink}">{labels[i]}</text>')
        parts.append(f'<use xlink:href="#i{i}" href="#i{i}" x="{x + 110}" y="{band + 700}" width="128" height="128"/>')
        parts.append(f'<use xlink:href="#i{i}" href="#i{i}" x="{x + 270}" y="{band + 732}" width="64" height="64"/>')
        parts.append(f'<use xlink:href="#i{i}" href="#i{i}" x="{x + 366}" y="{band + 748}" width="32" height="32"/>')
parts.append("</svg>")
open("preview-sheet.svg", "w").write("".join(parts))
