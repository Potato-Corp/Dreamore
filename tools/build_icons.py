"""Сборка иконок: assets/icons_src/*.pxl -> атлас assets/textures/icons_atlas.png + индекс .ron.

  python tools/build_icons.py

Что делает:
  * читает палитру palette.txt и каждый .pxl (директивы — см. tools/icon_sources.py);
  * проверяет размеры (16 или 24), символы и поле под обводку;
  * перекраска шаблонов (@ramp/@color/@swap), блик сверху-слева (@highlight);
  * сам рисует обводку в 1 пиксель — очень тёмный оттенок соседнего цвета (не чёрный);
  * кладёт всё в атлас клетками 24x24 (иконка 16x16 по центру) и пишет индекс id -> (x, y, w, h);
  * листы проверки x8 на тёмном и светлом фоне: target/icon_sheets/contact_x8.png (и x4 — обзор).
"""

import os
import sys

from PIL import Image, ImageDraw

ROOT = os.path.join(os.path.dirname(__file__), "..")
SRC = os.path.join(ROOT, "assets", "icons_src")
OUT_PNG = os.path.join(ROOT, "assets", "textures", "icons_atlas.png")
OUT_RON = os.path.join(ROOT, "assets", "textures", "icons_atlas.ron")
SHEETS = os.path.join(ROOT, "target", "icon_sheets")
CELL = 24
COLS = 8
# Цвет, к которому тянется обводка (тёмно-синий, не чёрный) и сколько от соседа остаётся.
OUTLINE_BASE = (14, 12, 26)
OUTLINE_KEEP = 0.26


def hex_rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def load_palette():
    pal = {}
    for line in open(os.path.join(SRC, "palette.txt"), encoding="utf-8"):
        line = line.split("#", 1)[0] if line.startswith("#") else line
        parts = line.split()
        if len(parts) >= 2 and len(parts[0]) == 1 and parts[1].startswith("#"):
            ch = parts[0]
            assert ch not in pal, f"символ {ch} в палитре дважды"
            assert not ch.isdigit() and ch != ".", f"символ {ch} занят"
            pal[ch] = hex_rgb(parts[1])
    return pal


def parse(path):
    directives, rows = {}, []
    for raw in open(path, encoding="utf-8"):
        line = raw.rstrip("\n").rstrip("\r")
        if not line.strip():
            continue
        if line.startswith("@"):
            key, _, val = line[1:].partition(" ")
            directives[key] = val.strip()
        else:
            rows.append(line)
    return directives, rows


def kv(s):
    out = {}
    for part in s.split():
        k, _, v = part.partition("=")
        out[k] = v
    return out


def render(name, pal, errors):
    d, rows = parse(os.path.join(SRC, f"{name}.pxl"))
    if "template" in d:
        td, rows = parse(os.path.join(SRC, "_templates", f"{d['template']}.pxl"))
        d = {**td, **d}
    if not rows:
        errors.append(f"{name}: пустая сетка")
        return None
    n = int(d.get("size", len(rows)))
    if n not in (16, 24):
        errors.append(f"{name}: размер {n}, нужен 16 или 24")
    if len(rows) != n or any(len(r) != n for r in rows):
        errors.append(f"{name}: сетка не {n}x{n} ({len(rows)} строк, ширины {sorted(set(map(len, rows)))})")
        return None
    swap = kv(d.get("swap", ""))
    ramp = kv(d.get("ramp", ""))
    color = {k: hex_rgb(v) for k, v in kv(d.get("color", "")).items()}
    off = (CELL - n) // 2
    px = [[None] * CELL for _ in range(CELL)]
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch == ".":
                continue
            ch = swap.get(ch, ch)
            if ch.isdigit():
                if ch in color:
                    c = color[ch]
                elif ch in ramp and ramp[ch] in pal:
                    c = pal[ramp[ch]]
                else:
                    errors.append(f"{name}: слот {ch} без цвета")
                    continue
            elif ch in pal:
                c = pal[ch]
            else:
                errors.append(f"{name}: неизвестный символ '{ch}' ({x},{y})")
                continue
            px[y + off][x + off] = c
    # Поле под обводку: у краёв клетки пикселей быть не должно.
    for y in range(CELL):
        for x in range(CELL):
            if px[y][x] and (x in (0, CELL - 1) or y in (0, CELL - 1)):
                errors.append(f"{name}: пиксель на краю ({x},{y}) — обводка обрежется")
                break
    if "highlight" in d:
        lit = [row[:] for row in px]
        for y in range(1, CELL):
            for x in range(1, CELL):
                c = px[y][x]
                if c and (px[y - 1][x] is None or px[y][x - 1] is None):
                    lit[y][x] = tuple(min(255, int(v + (255 - v) * 0.22)) for v in c)
        px = lit
    # Обводка по 4 соседям.
    out = [row[:] for row in px]
    for y in range(CELL):
        for x in range(CELL):
            if px[y][x]:
                continue
            nb = [px[yy][xx] for xx, yy in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1))
                  if 0 <= xx < CELL and 0 <= yy < CELL and px[yy][xx]]
            if nb:
                avg = [sum(c[i] for c in nb) / len(nb) for i in range(3)]
                out[y][x] = tuple(int(avg[i] * OUTLINE_KEEP + OUTLINE_BASE[i] * (1 - OUTLINE_KEEP)) for i in range(3))
    img = Image.new("RGBA", (CELL, CELL), (0, 0, 0, 0))
    for y in range(CELL):
        for x in range(CELL):
            if out[y][x]:
                img.putpixel((x, y), (*out[y][x], 255))
    return img


def sheet(items, scale, path):
    """Лист: каждая иконка x`scale` на тёмном и светлом фоне, подписи."""
    cw = CELL * scale
    rows = (len(items) + COLS - 1) // COLS
    lab = 14
    w = COLS * (cw + 6) + 6
    h = rows * (cw + lab + 6) + 6
    full = Image.new("RGB", (w * 2 + 10, h), (60, 60, 60))
    for half, bg in enumerate(((26, 28, 34), (216, 220, 228))):
        s = Image.new("RGB", (w, h), bg)
        dr = ImageDraw.Draw(s)
        for i, (name, img) in enumerate(items):
            x = 6 + (i % COLS) * (cw + 6)
            y = 6 + (i // COLS) * (cw + lab + 6)
            big = img.resize((cw, cw), Image.NEAREST)
            s.paste(big, (x, y + lab), big)
            dr.text((x, y), name, fill=(200, 200, 200) if half == 0 else (40, 40, 40))
        full.paste(s, (half * (w + 10), 0))
    full.save(path)
    print("sheet", os.path.relpath(path, ROOT), full.size)


def main():
    pal = load_palette()
    names = sorted(f[:-4] for f in os.listdir(SRC) if f.endswith(".pxl"))
    errors, items = [], []
    for n in names:
        img = render(n, pal, errors)
        if img is not None:
            items.append((n, img))
    for e in errors:
        print("ОШИБКА", e)
    rows = (len(items) + COLS - 1) // COLS
    atlas = Image.new("RGBA", (COLS * CELL, rows * CELL), (0, 0, 0, 0))
    index = []
    for i, (n, img) in enumerate(items):
        x, y = (i % COLS) * CELL, (i // COLS) * CELL
        atlas.paste(img, (x, y))
        index.append(f'    "{n}": ({x}, {y}, {CELL}, {CELL}),')
    atlas.save(OUT_PNG)
    with open(OUT_RON, "w", encoding="utf-8", newline="\n") as f:
        f.write("// Индекс атласа иконок (делает tools/build_icons.py): id -> (x, y, ширина, высота).\n{\n")
        f.write("\n".join(index) + "\n}\n")
    print(f"atlas {len(items)} icons -> {os.path.relpath(OUT_PNG, ROOT)}")
    os.makedirs(SHEETS, exist_ok=True)
    sheet(items, 8, os.path.join(SHEETS, "contact_x8.png"))
    sheet(items, 4, os.path.join(SHEETS, "contact_x4.png"))
    sys.exit(1 if errors else 0)


if __name__ == "__main__":
    main()
