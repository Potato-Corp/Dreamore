"""Кириллица для Syne Mono (OFL): в исходном шрифте её нет. Буквы собраны из латинских
(поворот, отражение, масштаб) и простых штрихов. python tools/make_font.py"""
import math
from fontTools.ttLib import TTFont
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.reverseContourPen import ReverseContourPen

SRC, OUT = "assets/fonts/SyneMono.ttf", "assets/fonts/DreamoreMono.ttf"
f = TTFont(SRC)
gs, cmap = f.getGlyphSet(), f.getBestCmap()
W, CAP, X = 550, 650, 500
K = X / CAP


def bounds(ch):
    g = f["glyf"][cmap[ord(ch)]]
    return g.xMin, g.yMin, g.xMax, g.yMax


def src(ch, box=None, fx=False, fy=False):
    """Латинский знак, вписанный в box (x0,y0,x1,y1), с отражениями."""
    x0, y0, x1, y1 = bounds(ch)
    b = box or (x0, y0, x1, y1)
    sx, sy = (b[2] - b[0]) / (x1 - x0), (b[3] - b[1]) / (y1 - y0)
    if fx:
        t = (-sx, b[2] + sx * x0)
    else:
        t = (sx, b[0] - sx * x0)
    u = (-sy, b[3] + sy * y0) if fy else (sy, b[1] - sy * y0)
    return ("g", ch, (t[0], 0, 0, u[0], t[1], u[1]), fx != fy)


def st(x0, y0, x1, y1, w=66):
    return ("s", x0, y0, x1, y1, w)


def draw(parts, ky=1.0):
    pen = TTGlyphPen(None)
    for p in parts:
        if p[0] == "g":
            m = list(p[2])
            m[3] *= ky
            m[5] *= ky
            out = ReverseContourPen(pen) if p[3] else pen
            rec = DecomposingRecordingPen(gs)
            gs[cmap[ord(p[1])]].draw(rec)
            rec.replay(TransformPen(out, m))
        else:
            _, x0, y0, x1, y1, w = p
            y0, y1 = y0 * ky, y1 * ky
            d = math.hypot(x1 - x0, y1 - y0)
            ux, uy = (x1 - x0) / d, (y1 - y0) / d
            h, c = w / 2, w * 0.3
            # Штрих со скошенными углами, по часовой стрелке.
            pts = [(0, h - c), (c, h), (d - c, h), (d, h - c), (d, -h + c), (d - c, -h), (c, -h), (0, -h + c)]
            pts = [(round(x0 + a * ux - b * uy), round(y0 + a * uy + b * ux)) for a, b in pts]
            pen.moveTo(pts[0])
            for q in pts[1:]:
                pen.lineTo(q)
            pen.closePath()
    return pen.glyph()


def lift(y):
    b = bounds("˘")
    return src("˘", (b[0], y, b[2], y + (b[3] - b[1])))


L, R, B, T = 75, 475, 33, 617
soft = src("P", (80, 0, 480, CAP), fy=True)
up = {
    "Б": [src("P", (80, 0, 480, CAP), fy=True), st(85, T, 450, T)],
    "Г": [src("L", (90, 0, 490, CAP), fy=True)],
    "Д": [st(60, B, 490, B), st(130, B, 190, T), st(160, T, 430, T), st(420, B, 420, T), st(66, -95, 66, 60), st(484, -95, 484, 60)],
    "Ж": [src("X", (15, 0, 535, CAP)), st(275, 0, 275, CAP, 62)],
    "З": [src("3", (80, 0, 470, CAP))],
    "И": [src("N", fx=True)],
    "Й": [src("N", fx=True), lift(CAP + 45)],
    "Л": [src("V", fy=True)],
    "П": [src("U", (75, 0, 475, CAP), fy=True)],
    "У": [src("y", (40, 0, 510, CAP))],
    "Ф": [src("O", (40, 110, 510, 560)), st(275, -20, 275, 670, 62)],
    "Ц": [src("U", (60, 0, 440, CAP)), st(400, B, 515, B), st(490, -110, 490, 60, 60)],
    "Ч": [src("h", (75, 0, 475, CAP), fx=True, fy=True)],
    "Ш": [st(70, 0, 70, CAP, 62), st(275, 20, 275, CAP, 62), st(480, 0, 480, CAP, 62), st(45, B, 505, B)],
    "Щ": [st(60, 0, 60, CAP, 60), st(245, 20, 245, CAP, 60), st(430, 0, 430, CAP, 60), st(35, B, 530, B), st(506, -110, 506, 60, 56)],
    "Ъ": [src("P", (150, 0, 510, CAP), fy=True), st(25, T, 190, T)],
    "Ы": [src("P", (45, 0, 360, CAP), fy=True), st(485, 0, 485, CAP, 62)],
    "Ь": [soft],
    "Э": [src("E", fx=True)],
    "Ю": [st(60, 0, 60, CAP, 62), st(60, 325, 220, 325, 60), src("O", (185, 0, 525, CAP))],
    "Я": [src("R", fx=True)],
}
same = dict(zip("АВЕКМНОРСТХЁ", "ABEKMHOPCTXË"))
low_same = dict(zip("аеорсухё", "aeopcyxë"))
glyphs = {}
for c, l in {**same, **low_same}.items():
    glyphs[c] = [src(l)]
glyphs.update(up)
low = {}
for c in "бвгджзийклмнптфцчшщъыьэюя":
    if c == "б":
        low[c] = draw([src("6", (75, 0, 475, 640))])
    elif c == "й":
        low[c] = draw([src("N", (bounds("N")[0], 0, bounds("N")[2], X), fx=True), lift(X + 45)])
    elif c == "ф":
        low[c] = draw([src("o", (40, 0, 510, X)), st(275, -150, 275, 640, 62)])
    else:
        low[c] = draw(glyphs[c.upper()], K)
done = {c: draw(p) for c, p in glyphs.items()} | low
order = f.getGlyphOrder()
for c, g in done.items():
    name = f"uni{ord(c):04X}"
    order.append(name)
    f["glyf"][name] = g
    g.recalcBounds(f["glyf"])
    f["hmtx"][name] = (W, g.xMin if g.numberOfContours else 0)
    for t in f["cmap"].tables:
        if t.isUnicode():
            t.cmap[ord(c)] = name
f.setGlyphOrder(order)
f["maxp"].numGlyphs = len(order)
for rec in f["name"].names:
    if rec.nameID in (1, 4, 6, 16):
        rec.string = "DreamoreMono" if rec.nameID == 6 else "Dreamore Mono"
for t in ("GSUB", "GPOS", "GDEF", "DSIG", "kern"):
    if t in f:
        del f[t]
f.save(OUT)
print(OUT, len(done))
