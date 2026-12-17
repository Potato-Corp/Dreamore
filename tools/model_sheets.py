"""shots/models_<n>.raw → png с подписями (src/model_sheet.rs)."""
import collections, glob, os
from PIL import Image, ImageDraw, ImageFont
T, C, R = 150, 6, 6
rows = collections.defaultdict(list)
for l in open("shots/models.txt", encoding="utf8"):
    n, i, name, isl = l.rstrip("\n").split("\t")
    rows[int(n)].append((int(i), name, isl))
f = ImageFont.truetype("arial.ttf", 13)
for n, items in rows.items():
    p = f"shots/models_{n}.raw"
    im = Image.frombytes("RGB", (C * 2 * T, R * T), open(p, "rb").read())
    d = ImageDraw.Draw(im)
    for i, name, isl in items:
        x, y = i % C * 2 * T, i // C * T
        d.rectangle([x, y, x + 2 * T - 1, y + T - 1], outline=(40, 50, 70))
        loose = isl.count(",")
        d.text((x + 3, y + 2), name + (f"  кусков {loose + 1}" if loose else ""), font=f, fill=(255, 255, 60) if loose else (255, 255, 255), stroke_width=2, stroke_fill=(0, 0, 0))
    im.save(f"shots/models_{n}.png")
    os.remove(p)
print(len(rows), "листов")
