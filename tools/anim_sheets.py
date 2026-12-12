"""Склеивает кадры плёнки (<инструмент>_<клип>_<NN>.png) в листы: 12 кадров 6x2 с прицелом
и следом, ниже — крупный кадр «луковица» (все кадры поверх фона) со следом головы и хвата.

След пишет игра: <инструмент>_<клип>_trail.txt (t, хват x y, голова x y в координатах экрана −1..1).
Жёлтый — голова, голубой — хват, красный круг — кадр удара.

python tools/anim_sheets.py target/anim_sheets/frames target/anim_sheets
"""

import os
import re
import sys
from collections import defaultdict

from PIL import Image, ImageDraw

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
groups = defaultdict(list)
for name in os.listdir(src):
    m = re.match(r"(.+)_(\d\d)\.png$", name)
    if m:
        groups[m.group(1)].append((int(m.group(2)), os.path.join(src, name)))

HEAD = (255, 215, 40)
GRIP = (70, 210, 255)


def read_trail(key):
    path = os.path.join(src, f"{key}_trail.txt")
    pts, impact = [], None
    if not os.path.exists(path):
        return pts, impact
    for line in open(path, encoding="utf-8"):
        if line.startswith("# impact"):
            impact = float(line.split()[2])
            continue
        if line.startswith("#") or not line.strip():
            continue
        t, gx, gy, hx, hy = map(float, line.split())
        pts.append((t, (gx, gy), (hx, hy)))
    return pts, impact


def to_px(p, x0, y0, w, h):
    return (x0 + (p[0] * 0.5 + 0.5) * w, y0 + (0.5 - p[1] * 0.5) * h)


def at(pts, t):
    return min(pts, key=lambda p: abs(p[0] - t)) if pts else None


def draw_trail(d, pts, impact, x0, y0, w, h, width=1, now=None):
    for idx, color in ((1, GRIP), (2, HEAD)):
        line = [to_px(p[idx], x0, y0, w, h) for p in pts]
        if len(line) > 1:
            d.line(line, fill=color, width=width)
    if impact is not None and impact >= 0 and pts:
        p = at(pts, impact)
        cx, cy = to_px(p[2], x0, y0, w, h)
        r = 2 + width * 2
        d.ellipse((cx - r, cy - r, cx + r, cy + r), outline=(255, 60, 60), width=max(1, width))
    if now is not None and pts:
        p = at(pts, now)
        for idx, color in ((1, GRIP), (2, HEAD)):
            cx, cy = to_px(p[idx], x0, y0, w, h)
            r = 2 + width
            d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=color)


def crosshair(d, cx, cy, r, color=(255, 60, 60)):
    d.line((cx - r, cy, cx + r, cy), fill=color)
    d.line((cx, cy - r, cx, cy + r), fill=color)


def onion(imgs, scale=2):
    """Все кадры поверх фона: фон — медиана кадров, инструмент из каждого кадра, поздние ярче.
    Считается на уменьшенных в `scale` раз кадрах (без numpy так быстрее)."""
    w, h = imgs[0].size
    small = [im.resize((w // scale, h // scale), Image.NEAREST) for im in imgs]
    data = [list(im.getdata()) for im in small]
    n = len(data)
    res = []
    for px in zip(*data):
        bg = tuple(sorted(c[k] for c in px)[n // 2] for k in range(3))
        cur = list(bg)
        for i, c in enumerate(px):
            if abs(c[0] - bg[0]) + abs(c[1] - bg[1]) + abs(c[2] - bg[2]) > 40:
                a = 0.35 + 0.65 * i / max(n - 1, 1)
                cur = [cur[k] * (1 - a) + c[k] * a for k in range(3)]
        res.append(tuple(int(v) for v in cur))
    im = Image.new("RGB", small[0].size)
    im.putdata(res)
    return im


COLS = 6
for key, items in sorted(groups.items()):
    items.sort()
    imgs = [Image.open(p).convert("RGB") for _, p in items]
    w, h = imgs[0].size
    pts, impact = read_trail(key)
    cw = 320
    ch = h * cw // w
    rows = (len(imgs) + COLS - 1) // COLS
    big_w = COLS * cw + (COLS - 1) * 4
    big_h = h * big_w // w
    sheet_w = COLS * cw + (COLS + 1) * 4
    sheet = Image.new("RGB", (sheet_w, rows * (ch + 18) + 4 + big_h + 22), (20, 20, 26))
    d = ImageDraw.Draw(sheet)
    n = len(imgs)
    for i, (idx, im) in enumerate(zip([k for k, _ in items], imgs)):
        x = 4 + (i % COLS) * (cw + 4)
        y = 4 + (i // COLS) * (ch + 18)
        sheet.paste(im.resize((cw, ch), Image.NEAREST), (x, y + 14))
        t = idx / (n - 1)
        draw_trail(d, pts, impact, x, y + 14, cw, ch, width=1, now=t)
        crosshair(d, x + cw // 2, y + 14 + ch // 2, 4)
        d.text((x + 2, y), f"{key}  t={t:.2f}", fill=(230, 230, 230))
    # Луковица со следом.
    y0 = rows * (ch + 18) + 4
    d.text((6, y0 + 4), f"{key}: all frames + trail (yellow head, cyan grip, red ring impact)", fill=(230, 230, 230))
    sheet.paste(onion(imgs).resize((big_w, big_h), Image.NEAREST), (4, y0 + 18))
    draw_trail(d, pts, impact, 4, y0 + 18, big_w, big_h, width=3)
    crosshair(d, 4 + big_w // 2, y0 + 18 + big_h // 2, 12)
    path = os.path.join(out, f"{key}.png")
    sheet.save(path)
    print("sheet", path, len(imgs))
