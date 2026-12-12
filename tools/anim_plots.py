"""Графики ударов из симуляции (feel.rs): путь по экрану и угловые скорости по времени.

Слева — кадр 16:9 с прицелом: путь головы (жёлтый) и хвата (голубой) первого удара, точки —
каждый кадр 60 FPS (чем реже точки, тем быстрее); второй удар подряд — оранжевый и синий.
Красное кольцо — кадр удара. Справа — угловая скорость, °/с: плечо (ArmPivot, синий),
инструмент в кадре (ToolPivot в мире, красный), кисть (инструмент относительно руки, зелёный);
второй удар — бледнее. Вертикаль — кадр удара.

python tools/anim_plots.py target/anim_sheets/sim target/anim_sheets
(файлы пишет `cargo test --release dump_sims -- --ignored` или плёнка в игре)
"""

import os
import re
import sys

from PIL import Image, ImageDraw

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)

HEAD = (255, 215, 40)
GRIP = (70, 210, 255)
HEAD2 = (255, 130, 40)
GRIP2 = (60, 90, 255)
ARM = (90, 150, 255)
TOOL = (255, 80, 80)
WRIST = (90, 220, 110)
BG = (22, 22, 28)
FG = (225, 225, 225)


def read_trail(path):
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


def read_speed(path):
    a, b = [], []
    for line in open(path, encoding="utf-8"):
        if line.startswith("#"):
            continue
        p = line.split()
        t = float(p[0])
        if p[1] != "-":
            a.append((t, float(p[1]), float(p[2]), float(p[3]), p[4] == "1", float(p[5])))
        if len(p) > 6 and p[6] != "-":
            b.append((t, float(p[6]), float(p[7]), float(p[8]), p[9] == "1", float(p[10])))
    return a, b


def plot(key):
    t1, imp1 = read_trail(os.path.join(src, f"{key}_trail.txt"))
    t2, imp2 = read_trail(os.path.join(src, f"{key}_trail2.txt"))
    s1, s2 = read_speed(os.path.join(src, f"{key}_speed.txt"))
    W, H = 640, 360
    PW = 560
    img = Image.new("RGB", (W + PW + 30, H + 40), BG)
    d = ImageDraw.Draw(img)
    x0, y0 = 10, 30
    d.rectangle((x0, y0, x0 + W, y0 + H), outline=(90, 90, 100))
    d.text((x0, 8), f"{key}: path on screen (yellow/cyan = swing 1, orange/blue = swing 2, red ring = impact)", fill=FG)
    cx, cy = x0 + W / 2, y0 + H / 2
    d.line((cx - 10, cy, cx + 10, cy), fill=(255, 60, 60))
    d.line((cx, cy - 10, cx, cy + 10), fill=(255, 60, 60))

    def px(p):
        return (x0 + (p[0] * 0.5 + 0.5) * W, y0 + (0.5 - p[1] * 0.5) * H)

    for pts, imp, cols, w in ((t2, imp2, (GRIP2, HEAD2), 1), (t1, imp1, (GRIP, HEAD), 2)):
        for idx, col in ((1, cols[0]), (2, cols[1])):
            line = [px(p[idx]) for p in pts]
            if len(line) > 1:
                d.line(line, fill=col, width=w)
            for q in line:
                d.ellipse((q[0] - 1.5, q[1] - 1.5, q[0] + 1.5, q[1] + 1.5), fill=col)
        if imp is not None and imp >= 0 and pts:
            p = min(pts, key=lambda p: abs(p[0] - imp))
            q = px(p[2])
            d.ellipse((q[0] - 7, q[1] - 7, q[0] + 7, q[1] + 7), outline=(255, 50, 50), width=2)
    # Скорости.
    gx0, gy0, gw, gh = W + 25, y0, PW - 10, H
    d.rectangle((gx0, gy0, gx0 + gw, gy0 + gh), outline=(90, 90, 100))
    allv = [v for row in s1 + s2 for v in row[1:4]]
    gmax = max([r[5] for r in s1 + s2] + [0.1]) * 1.05
    vmax = max(allv + [100.0]) * 1.05
    tmax = max([r[0] for r in s1 + s2] + [0.1])
    for frac in (0.25, 0.5, 0.75):
        y = gy0 + gh - frac * gh
        d.line((gx0, y, gx0 + gw, y), fill=(45, 45, 55))
        d.text((gx0 + 3, y - 12), f"{vmax * frac:.0f}°/s", fill=(130, 130, 140))
    for i in range(int(tmax / 0.1) + 1):
        x = gx0 + i * 0.1 / tmax * gw
        d.line((x, gy0 + gh, x, gy0 + gh + 4), fill=(130, 130, 140))
        d.text((x - 8, gy0 + gh + 5), f"{i * 0.1:.1f}s", fill=(130, 130, 140))
    d.text((gx0, 8), "angular speed: blue = ArmPivot (shoulder), red = ToolPivot (tool, world), green = wrist", fill=FG)
    d.text((gx0 + gw - 170, gy0 + 4), f"grey: fist speed, max {gmax:.1f} m/s", fill=(200, 200, 200))

    def curve(rows, i, col):
        pts = [(gx0 + r[0] / tmax * gw, gy0 + gh - r[i] / vmax * gh) for r in rows]
        if len(pts) > 1:
            d.line(pts, fill=col, width=2 if rows is s1 else 1)

    def faint(c):
        return tuple(int(v * 0.45 + 22 * 0.55) for v in c)

    for rows, k in ((s2, faint), (s1, lambda c: c)):
        pts = [(gx0 + r[0] / tmax * gw, gy0 + gh - r[5] / gmax * gh) for r in rows]
        if len(pts) > 1:
            d.line(pts, fill=k((200, 200, 200)), width=1)
        curve(rows, 1, k(ARM))
        curve(rows, 3, k(WRIST))
        curve(rows, 2, k(TOOL))
        for r in rows:
            if r[4]:
                x = gx0 + r[0] / tmax * gw
                d.line((x, gy0, x, gy0 + gh), fill=k((255, 60, 60)))
    path = os.path.join(out, f"{key}_plot.png")
    img.save(path)
    # Пики: время пика каждого слоя (для проверки цепочки).
    def peak(i):
        r = max(s1, key=lambda r: r[i]) if s1 else (0, 0, 0, 0)
        return r[0], r[i]
    hit = next((r[0] for r in s1 if r[4]), None)
    pa, pt, pw = peak(1), peak(2), peak(3)
    print(f"{key}: удар {hit}s; пик плеча {pa[0]:.3f}s {pa[1]:.0f}°/s, инструмента {pt[0]:.3f}s {pt[1]:.0f}°/s, кисти {pw[0]:.3f}s {pw[1]:.0f}°/s")
    return path


keys = sorted({m.group(1) for n in os.listdir(src) if (m := re.match(r"(.+)_speed\.txt$", n))})
for k in keys:
    plot(k)
