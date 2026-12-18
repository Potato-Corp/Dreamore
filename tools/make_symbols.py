"""Шрифт значков меню `assets/fonts/DreamoreSymbols.ttf`: нужные символы из DejaVu Sans + два своих (⧉ и корзина U+E000:
место 🗑, знаки выше U+FFFF в игре не находятся).

Раньше значки брались из C:/Windows/Fonts/seguisym.ttf: где этого файла нет, вместо них были белые квадраты.
Ещё дописывает в шрифт игры `DreamoreMono.ttf` знаки ▲▼█░№ (автомат, Облучатель, сектор): после `make_font.py`
запускать заново.
Запуск: python tools/make_symbols.py <DejaVuSans.ttf>   (https://dejavu-fonts.github.io, версия 2.37)
Новый символ — добавить в KEEP и запустить снова.
"""
import sys
from pathlib import Path
from fontTools import subset
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

KEEP = "▶⚙✕✚✔✎⌂★✦•→←▲▼█░№"
OUT = Path(__file__).resolve().parent.parent / "assets" / "fonts" / "DreamoreSymbols.ttf"

font = TTFont(sys.argv[1])
opt = subset.Options()
opt.layout_features, opt.hinting, opt.notdef_outline, opt.name_IDs = [], False, True, ["*"]
s = subset.Subsetter(opt)
s.populate(text=KEEP + " ")
s.subset(font)


def rect(pen, x0, y0, x1, y1, hole=False):
    pts = [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]
    for i, p in enumerate(reversed(pts) if hole else pts):
        (pen.lineTo if i else pen.moveTo)(p)
    pen.closePath()


def copy_glyph(pen):
    # Два листа: передний целиком, от заднего видны верх и правый край.
    rect(pen, 150, 0, 1010, 860)
    rect(pen, 290, 140, 870, 720, True)
    rect(pen, 470, 1180, 1330, 1320)
    rect(pen, 1190, 320, 1330, 1180)
    rect(pen, 470, 1000, 610, 1180)
    rect(pen, 1110, 320, 1190, 460)


def bin_glyph(pen):
    # Крышка с ручкой и ведро с тремя прорезями.
    rect(pen, 150, 1130, 1330, 1270)
    rect(pen, 540, 1270, 940, 1400)
    rect(pen, 250, -60, 1230, 1030)
    for x in (440, 680, 920):
        rect(pen, x, 110, x + 120, 860, True)


for code, name, draw in ((0x29C9, "uni29C9", copy_glyph), (0xE000, "uniE000", bin_glyph)):
    pen = TTGlyphPen(None)
    draw(pen)
    font.setGlyphOrder(font.getGlyphOrder() + [name])
    font["glyf"][name] = pen.glyph()
    font["hmtx"][name] = (1480, 150)
    for t in font["cmap"].tables:
        if t.isUnicode():
            t.cmap[code] = name

# Лицензия Bitstream Vera: изменённый шрифт обязан называться иначе.
for n in font["name"].names:
    if n.nameID in (1, 3, 4, 6, 16):
        n.string = "DreamoreSymbols"
font.save(OUT)

# Знаки шрифта игры: в ширину его буквы.
from fontTools.pens.transformPen import TransformPen

GAME = OUT.with_name("DreamoreMono.ttf")
game, src = TTFont(GAME), TTFont(sys.argv[1])
cmap, glyphs = src.getBestCmap(), src.getGlyphSet()
step = game["hmtx"][game.getBestCmap()[ord("0")]][0]
for ch in "▲▼█░№":
    if ord(ch) in game.getBestCmap():
        continue
    old, name = cmap[ord(ch)], f"uni{ord(ch):04X}"
    k = step / src["hmtx"][old][0]
    pen = TTGlyphPen(None)
    # Составные знаки раскладываются на контуры: их частей в шрифте игры нет.
    from fontTools.pens.recordingPen import DecomposingRecordingPen
    rec = DecomposingRecordingPen(glyphs)
    glyphs[old].draw(rec)
    rec.replay(TransformPen(pen, (k, 0, 0, k, 0, 0)))
    game.setGlyphOrder(game.getGlyphOrder() + [name])
    game["glyf"][name] = pen.glyph()
    game["glyf"][name].recalcBounds(game["glyf"])
    game["hmtx"][name] = (step, game["glyf"][name].xMin)
    for t in game["cmap"].tables:
        if t.isUnicode():
            t.cmap[ord(ch)] = name
game.save(GAME)
print(GAME, GAME.stat().st_size)

print(OUT, OUT.stat().st_size, "".join(map(chr, sorted(font.getBestCmap()))))
