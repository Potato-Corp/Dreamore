"""Надпись DEMO под логотипом (assets/demo.png) в стиле title.png: пиксельные буквы,
ступенчатый оранжевый градиент, тёмный объём вниз-вправо, тёмно-фиолетовый контур и такое же
отражение снизу, как у логотипа (`reflection` из scripts/make_title.py).
Запуск: python tools/demo_title.py"""
from PIL import Image, ImageDraw, ImageFont, ImageChops

SCALE = 6  # пиксель надписи = 6 пикселей картинки, как у логотипа
FONT = "assets/fonts/PixelifySans.ttf"
TEXT = "DEMO"
# Цвета логотипа сверху вниз (снято с title.png).
BANDS = [(255, 244, 168), (255, 232, 165), (255, 214, 92), (255, 176, 52), (250, 136, 34), (230, 96, 26)]
SIDE = [(170, 58, 24), (138, 42, 22)]
OUTLINE = (24, 16, 44)

font = ImageFont.truetype(FONT, 22)
try:
    font.set_variation_by_name("Bold")
except Exception:
    pass
l, t, r, b = font.getbbox(TEXT)
w, h = r - l + 8, b - t + 8
mask = Image.new("L", (w, h), 0)
ImageDraw.Draw(mask).text((3 - l, 3 - t), TEXT, font=font, fill=255)
mask = mask.point(lambda v: 255 if v > 110 else 0)

img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
# Объём: две копии со сдвигом.
for k, c in [(2, SIDE[1]), (1, SIDE[0])]:
    img.paste(Image.new("RGBA", (w, h), c + (255,)), (0, 0), ImageChops.offset(mask, k, k))
# Лицо: полосы градиента по высоте букв.
ys = [y for y in range(h) if any(mask.getpixel((x, y)) for x in range(w))]
top, bot = min(ys), max(ys)
face = Image.new("RGBA", (w, h))
for y in range(h):
    i = min(len(BANDS) - 1, max(0, (y - top) * len(BANDS) // (bot - top + 1)))
    for x in range(w):
        face.putpixel((x, y), BANDS[i] + (255,))
img.paste(face, (0, 0), mask)
# Контур вокруг всего (лицо + объём).
body = img.split()[3].point(lambda v: 255 if v else 0)
ring = Image.new("L", (w, h), 0)
for dx, dy in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)]:
    ring = ImageChops.lighter(ring, ImageChops.offset(body, dx, dy))
ring = ImageChops.subtract(ring, body)
img.paste(Image.new("RGBA", (w, h), OUTLINE + (255,)), (0, 0), ring)
img = img.crop(img.getbbox())
# Отражение как у логотипа: перевёрнуто, сжато вдвое, строки волной, тает книзу; отступ 1 пиксель.
import math
src = img.transpose(Image.FLIP_TOP_BOTTOM)
rh = src.height // 2
refl = Image.new("RGBA", (img.width, rh), (0, 0, 0, 0))
for y in range(rh):
    row = src.crop((0, y * 2, img.width, y * 2 + 1))
    shift = round(math.sin(y * 0.8) * 1.5)
    fade = int(110 * (1 - y / rh))
    r, g, b, a = row.split()
    a = a.point(lambda v: v * fade // 255)
    refl.paste(Image.merge("RGBA", (r, g, b, a)), (shift, y))
full = Image.new("RGBA", (img.width, img.height + 1 + rh), (0, 0, 0, 0))
full.alpha_composite(img, (0, 0))
full.alpha_composite(refl, (0, img.height + 1))
img = full
img = img.resize((img.width * SCALE, img.height * SCALE), Image.NEAREST)
img.save("assets/demo.png")
print("assets/demo.png", img.size)
