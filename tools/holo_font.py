"""Буквы для голограмм (src/structures/holo.rs): пиксели Monocraft в текст.
Строка: буква кодом, ширина шага, ряды сверху вниз (шестнадцатеричные, старший бит слева).
Запуск из папки проекта: python tools/holo_font.py"""
import sys
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

SRC = "assets/fonts/Monocraft.ttf"
t = TTFont(SRC)
cmap = t.getBestCmap()
upem = t["head"].unitsPerEm
adv = t["hmtx"][cmap[ord("A")]][0]
# Шаг буквы Monocraft — 6 пикселей.
px = adv / 6
size = round(upem / px)
f = ImageFont.truetype(SRC, size)
chars = [chr(c) for c in range(33, 127)] + [chr(c) for c in range(0x410, 0x450)] + list("Ёё—«»…")
W, H = 8, 13
out = []
for ch in chars:
    if ord(ch) not in cmap:
        print("нет в шрифте:", ch)
        continue
    im = Image.new("1", (W, H))
    ImageDraw.Draw(im).text((0, 1), ch, font=f, fill=1)
    rows = [sum((1 << (W - 1 - x)) for x in range(W) if im.getpixel((x, y))) for y in range(H)]
    out.append(f"{ord(ch):x} " + "".join(f"{r:02x}" for r in rows))
    if len(sys.argv) > 1 and ch in sys.argv[1]:
        print(ch, *("".join("#" if r >> (W - 1 - x) & 1 else "." for x in range(W)) for r in rows), sep="\n")
open("assets/config/holo_font.txt", "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
print("размер", size, "букв", len(out))
