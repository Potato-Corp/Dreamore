"""Палитры из референсов (docs/reference) -> assets/palettes/<материал>.json.

Для каждого материала вырезается кусок референса и сжимается до N цветов (PIL k-means).
Цвета сортируются от тёмного к светлому, у каждого доля площади. Это исходник палитр,
дальше их подкручивают руками. Запуск: python tools/extract_palettes.py
"""
import json, os
from PIL import Image

REF = "docs/reference"
OUT = "assets/palettes"
# материал: [(файл, (x0, y0, x1, y1)), ...], число цветов
CROPS = {
    "sky":        ([("01_floating_amethyst", (0, 60, 80, 128))], 4),
    "amethyst":   ([("01_floating_amethyst", (85, 0, 175, 60))], 6),
    "rock_light": ([("01_floating_amethyst", (85, 60, 175, 118))], 5),
    "opal":       ([("02_opal_tooltip", (125, 75, 180, 145))], 6),
    "wood_pier":  ([("02_opal_tooltip", (0, 120, 120, 203)), ("05_crystal_row_peridot", (0, 380, 526, 492))], 5),
    "water":      ([("02_opal_tooltip", (60, 0, 150, 30)), ("05_crystal_row_peridot", (250, 100, 500, 160))], 5),
    "tooltip":    ([("02_opal_tooltip", (210, 30, 320, 115))], 6),
    "grass":      ([("03_basic_mine_entrance", (0, 260, 500, 448))], 6),
    "wood_frame": ([("03_basic_mine_entrance", (125, 100, 155, 195))], 5),
    "wood_table": ([("04_bismuth_table", (140, 220, 360, 330))], 5),
    "bismuth":    ([("04_bismuth_table", (170, 160, 230, 240))], 6),
    "aquamarine": ([("05_crystal_row_peridot", (20, 80, 110, 200))], 6),
    "magenta":    ([("05_crystal_row_peridot", (125, 120, 190, 200))], 6),
    "peridot":    ([("05_crystal_row_peridot", (215, 130, 300, 280))], 6),
    "rose":       ([("05_crystal_row_peridot", (310, 240, 400, 330))], 6),
    "purple":     ([("05_crystal_row_peridot", (430, 240, 515, 330))], 6),
    "timber_mine":([("06_mine_corridor", (170, 180, 205, 280))], 5),
    "rock_mine":  ([("06_mine_corridor", (30, 100, 120, 240)), ("07_mine_wall_cyan_crystal", (320, 200, 510, 440))], 6),
    "cyan_mine":  ([("07_mine_wall_cyan_crystal", (210, 140, 330, 290))], 6),
}

def palette(parts, n):
    imgs = [Image.open(f"{REF}/{f}.png").convert("RGB").crop(box) for f, box in parts]
    w = sum(i.width for i in imgs); h = max(i.height for i in imgs)
    sheet = Image.new("RGB", (w, h)); x = 0
    for i in imgs:
        sheet.paste(i, (x, 0)); x += i.width
    # маска: куски разной высоты, пустое не считаем
    pixels = [p for i in imgs for p in i.getdata()]
    flat = Image.new("RGB", (len(pixels), 1)); flat.putdata(pixels)
    q = flat.quantize(colors=n, method=Image.Quantize.MEDIANCUT, kmeans=4)
    pal = q.getpalette()[: n * 3]; counts = q.getcolors()
    total = sum(c for c, _ in counts)
    rows = []
    for c, idx in counts:
        r, g, b = pal[idx * 3: idx * 3 + 3]
        rows.append({"hex": f"#{r:02x}{g:02x}{b:02x}", "share": round(c / total, 3),
                     "luma": round(0.2126 * r + 0.7152 * g + 0.0722 * b, 1)})
    rows.sort(key=lambda r: r["luma"])
    return rows

os.makedirs(OUT, exist_ok=True)
for name, (parts, n) in CROPS.items():
    rows = palette(parts, n)
    with open(f"{OUT}/{name}.json", "w") as f:
        json.dump({"material": name, "source": [p[0] for p in parts], "colors": rows}, f, indent=1)
    print(f"{name:12}", " ".join(r["hex"] for r in rows))
