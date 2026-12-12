"""Сравнение снимков витрины с референсами.

Для каждой позы <имя>.png и <имя>_nudge.png (камера сдвинута на 5 мм) в папке снимков:
  * compare_<имя>.png — снимок (увеличен без сглаживания) рядом с референсом той же высоты;
  * diff_<имя>.png    — изменившиеся пиксели между двумя кадрами (белые), считает их долю;
  * гистограмма яркости: доля тёмных (<40), средних и светлых (>200) пикселей.
Запуск: python tools/compare_shots.py target/shots
"""
import os, sys
from PIL import Image, ImageChops

shots = sys.argv[1] if len(sys.argv) > 1 else "target/shots"
refs = "docs/reference"
ref_for = {"01": "01_floating_amethyst", "02": "02_opal_tooltip", "04": "04_bismuth_table", "03": "03_basic_mine_entrance",
           "05": "05_crystal_row_peridot", "06": "06_mine_corridor", "07": "07_mine_wall_cyan_crystal"}
for f in sorted(os.listdir(shots)):
    if not f.endswith(".png") or "_nudge" in f or f.startswith(("compare_", "diff_", "window")):
        continue
    name = f[:-4]
    a = Image.open(os.path.join(shots, f)).convert("RGB")
    nudge = os.path.join(shots, name + "_nudge.png")
    line = f"{name:24} {a.width}x{a.height}"
    lum = a.convert("L").get_flattened_data()
    n = len(lum)
    dark = sum(1 for v in lum if v < 40) / n
    light = sum(1 for v in lum if v > 200) / n
    colors = len(a.getcolors(1 << 20) or [])
    line += f"  dark {dark:.0%} light {light:.0%} colors {colors}"
    if os.path.exists(nudge):
        b = Image.open(nudge).convert("RGB")
        d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 8 else 0)
        changed = sum(1 for v in d.get_flattened_data() if v) / n
        d.save(os.path.join(shots, f"diff_{name}.png"))
        line += f"  shimmer {changed:.1%}"
    ref = ref_for.get(name[:2])
    if ref:
        r = Image.open(f"{refs}/{ref}.png").convert("RGB")
        h = 540
        k = max(1, h // a.height)
        big = a.resize((a.width * k, a.height * k), Image.NEAREST)
        r2 = r.resize((round(r.width * big.height / r.height), big.height), Image.NEAREST)
        sheet = Image.new("RGB", (big.width + r2.width + 8, big.height), "black")
        sheet.paste(big, (0, 0)); sheet.paste(r2, (big.width + 8, 0))
        sheet.save(os.path.join(shots, f"compare_{name}.png"))
    print(line)
