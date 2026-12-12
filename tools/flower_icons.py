"""Исходники иконок цветов и цветочных красителей (правки 2026-12-12) → assets/icons_src/*.pxl.

  python tools/flower_icons.py && python tools/build_icons.py

Цветок: стебель с листом снизу слева, головка справа сверху (лепестки по виду, середина).
Краситель: баночка с пробкой, краска цвета цветка. Цвета — как у `nature::flowers::Species`.
"""
import math
import os

OUT = os.path.join(os.path.dirname(__file__), "..", "assets", "icons_src")

# id: (лепестки светлый, основной, тень), середина (свет, тень), лепестков (0 — шарик клевера), id красителя, цвет краски
SPECIES = {
    "daisy": (("#ffffff", "#f2f0e6", "#c9c3c6"), ("#ffd23a", "#d49a12"), 8, "dye_white", ("#ffffff", "#ecebe4", "#b9b7ae")),
    "buttercup": (("#fff27a", "#ffd418", "#d19a0c"), ("#e0b010", "#9c740a"), 5, "dye_yellow", ("#fff08a", "#f5c428", "#c08a10")),
    "cornflower": (("#9ab8ff", "#4a6cf2", "#2c3fa8"), ("#6a4aa0", "#3a2660"), 8, "dye_blue", ("#8fb0ff", "#4064e0", "#243a96")),
    "poppy": (("#ff7a5a", "#e8261c", "#a01410"), ("#2a1c1c", "#120a0a"), 4, "dye_red", ("#ff8a72", "#d22a22", "#8c1410")),
    "clover": (("#ffd0e6", "#ec88b8", "#b8508a"), ("#ec88b8", "#b8508a"), 0, "dye_pink", ("#ffc8e0", "#ea84b6", "#b04c84")),
}
STEM = ("#7fc04a", "#4d8a2c")


def flower(petal, heart, lobes):
    g = [["." for _ in range(16)] for _ in range(16)]
    # Стебель: от (4,14) к (9,7), лист влево.
    for i in range(9):
        t = i / 8
        x, y = round(4 + 5 * t), round(14 - 7 * t)
        g[y][x] = "5" if i % 3 == 0 else "4"
    for x, y in [(3, 10), (2, 9), (3, 9), (4, 10), (2, 8)]:
        g[y][x] = "4"
    g[10][2] = "5"
    cx, cy = 10.0, 5.0
    for y in range(16):
        for x in range(16):
            dx, dy = x + 0.5 - cx - 0.5, y + 0.5 - cy - 0.5
            r = math.hypot(dx, dy)
            th = math.atan2(dy, dx)
            if lobes == 0:
                edge = 3.6 + 0.35 * math.sin(th * 7)
                if r < edge:
                    g[y][x] = "1" if dx + dy < -1.5 else ("3" if dx + dy > 2.0 else "2")
                continue
            edge = 2.6 + 1.6 * abs(math.cos(th * lobes / 2))
            if r < edge:
                if r < 1.5:
                    g[y][x] = "6" if dx + dy < 0 else "7"
                else:
                    g[y][x] = "1" if dx + dy < -1.5 else ("3" if dx + dy > 2.5 else "2")
    colors = {"1": petal[0], "2": petal[1], "3": petal[2], "4": STEM[0], "5": STEM[1], "6": heart[0], "7": heart[1]}
    return colors, ["".join(r) for r in g]


DYE = [
    "................",
    "................",
    ".....555555.....",
    ".....588885.....",
    "....23333334....",
    "....12222234....",
    "...1777777764...",
    "...1766666664...",
    "...1766666644...",
    "...1766666644...",
    "...1766666644...",
    "...1766666644...",
    "...1466666444...",
    "....44444444....",
    "................",
    "................",
]


def write(name, colors, rows):
    assert len(rows) == 16 and all(len(r) == 16 for r in rows), name
    head = "@size 16\n@highlight\n@color " + " ".join(f"{k}={v}" for k, v in sorted(colors.items())) + "\n"
    with open(os.path.join(OUT, name + ".pxl"), "w", encoding="utf-8", newline="\n") as f:
        f.write(head + "\n".join(rows) + "\n")
    print("wrote", name)


for fid, (petal, heart, lobes, did, paint) in SPECIES.items():
    write(fid, *flower(petal, heart, lobes))
    # Стекло, пробка, краска: 7 — блик краски, 6 — краска, 4 — тень стекла/краски.
    write(did, {"1": "#ffffff", "2": "#c6ecf2", "3": "#8fc7d4", "4": paint[2], "5": "#8a5a2c", "6": paint[1], "7": paint[0], "8": "#b07a40"}, DYE)
