"""Картинки карточек режимов (окно «Новый мир»): assets/ui/mode_*.png, 92x124, показываются 2:1.

python tools/mode_cards.py [папка для просмотра x5]
Гладкие формы, переходы шахматкой Байера — как экран игры.
"""
import sys
from pathlib import Path
import numpy as np
from PIL import Image

W, H = 92, 124
OUT = Path(__file__).resolve().parent.parent / "assets" / "ui"
Y, X = np.mgrid[0:H, 0:W].astype(float)
X += 0.5
Y += 0.5
B = np.array([[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]) / 16.0
DITH = np.tile(B, (H // 4 + 1, W // 4 + 1))[:H, :W]
rng = np.random.default_rng(7)


def ramp(t, colors, steps=None):
    """Ступенчатый градиент: между ступенями — шахматка."""
    c = np.array(colors, float)
    n = (steps or (len(c) * 3 - 2)) - 1
    q = np.clip(np.floor(np.clip(t, 0, 1) * n + DITH), 0, n) / n * (len(c) - 1)
    i = np.minimum(q.astype(int), len(c) - 2)
    f = (q - i)[..., None]
    return c[i] * (1 - f) + c[i + 1] * f


def put(img, mask, color, a=1.0):
    k = (np.asarray(mask, float) * a)[..., None]
    img[:] = img * (1 - k) + np.asarray(color, float) * k


def add(img, k, color):
    img += np.clip(k, 0, None)[..., None] * np.asarray(color, float)


def ell(cx, cy, rx, ry):
    return np.sqrt(((X - cx) / rx) ** 2 + ((Y - cy) / ry) ** 2)


def glow(cx, cy, r, p=2.0):
    v = np.exp(-((np.hypot(X - cx, Y - cy) / r) ** p))
    return np.floor(v * 9 + DITH) / 9


def seg(x0, y0, x1, y1, w0, w1=None):
    w1 = w0 if w1 is None else w1
    dx, dy = x1 - x0, y1 - y0
    t = np.clip(((X - x0) * dx + (Y - y0) * dy) / (dx * dx + dy * dy), 0, 1)
    return np.hypot(X - x0 - t * dx, Y - y0 - t * dy) <= w0 + (w1 - w0) * t


def stars(img, n, ymax, col=(255, 255, 255)):
    for _ in range(n):
        x, y = rng.integers(0, W), int(rng.integers(0, ymax))
        img[y, x] = img[y, x] * 0.25 + np.array(col) * (0.45 + 0.3 * rng.random())


def cloud(img, cx, cy, s, top, low):
    balls = [(0, 0, 8), (-9, 2, 6), (9, 2, 6.5), (-16, 4.5, 4), (16, 4.5, 4.2), (4, -4, 6), (-5, -3, 5)]
    m = np.zeros((H, W), bool)
    for x, y, r in balls:
        m |= np.hypot(X - cx - x * s, Y - cy - y * s) < r * s
    m &= Y < cy + 6 * s
    c = ramp((Y - (cy - 9 * s)) / (15 * s), [top, low], 5)
    put(img, m, c)


def crystal(img, x, y, h, w, lean, light, mid, dark):
    """Гранёная призма с острым верхом, основание в (x, y)."""
    t = (y - Y) / h
    cx = x + lean * t * h
    half = np.where(t > 0.72, w * (1 - t) / 0.28, w)
    u = (X - cx) / np.maximum(half, 0.1)
    m = (t >= 0) & (t <= 1) & (np.abs(u) <= 1)
    put(img, m & (u < -0.25), light)
    put(img, m & (u >= -0.25) & (u < 0.4), mid)
    put(img, m & (u >= 0.4), dark)
    put(img, m & (np.abs(u + 0.25) < 0.5 / np.maximum(half, 0.6)), np.minimum(np.array(light) + 40, 255))


def palm(img, x, y, h, lean, s, trunk, leaf, leaf_hi):
    px, py = x, y
    for i in range(1, 9):
        t = i / 8
        nx, ny = x + lean * t * t, y - h * t
        put(img, seg(px, py, nx, ny, 1.5 * s * (1 - 0.4 * t)), np.array(trunk) * (1.0 if i % 2 else 0.82))
        px, py = nx, ny
    for a, l in [(-2.9, 12), (-2.3, 11), (-1.2, 9), (-0.7, 12), (-0.1, 12), (0.35, 10), (2.75, 10)]:
        ox, oy = px, py
        for i in range(1, 7):
            t = i / 6
            nx = px + np.cos(a) * l * s * t
            ny = py + np.sin(a) * l * s * t * 0.8 + 6.5 * s * t * t
            put(img, seg(ox, oy, nx, ny, 1.7 * s * (1 - t * 0.75)), leaf)
            put(img, seg(ox, oy - 0.8, nx, ny - 0.8, 0.6 * s * (1 - t * 0.6)), leaf_hi)
            ox, oy = nx, ny


def isle(img, cx, cy, rx, up, down, grass, rock):
    """Летающий остров: мягкий верх, скала сужается книзу."""
    u = (X - cx) / rx
    top = cy - up * np.sqrt(np.clip(1 - u * u, 0, 1))
    jag = 0.8 * np.sin(X * 0.9 + cx) + 0.8 * np.sin(X * 0.37 + cy)
    bot = cy + down * np.clip(1 - np.abs(u) ** 1.25, 0, 1) + jag * (np.abs(u) < 0.85)
    body = (np.abs(u) < 1) & (Y >= cy - 1) & (Y <= bot)
    put(img, body, ramp((Y - cy) / down * 0.65 + u * 0.28 + 0.22, rock, 6))
    put(img, (np.abs(u) < 1) & (Y >= top) & (Y <= cy + 1.5 + 0.9 * np.sin(X * 1.1)), ramp((Y - top) / (up + 2) * 0.8 + u * 0.15, grass, 5))


def creative():
    img = ramp(Y / H, [(72, 60, 168), (146, 98, 216), (238, 146, 208), (255, 206, 186)], 13)
    stars(img, 26, 42)
    add(img, glow(66, 27, 27) * 0.30, (255, 220, 255))
    r = ell(66, 27, 15, 15)
    put(img, r < 1, ramp((X - 51 + Y - 12) / 56, [(255, 248, 232), (255, 206, 222), (196, 150, 226)], 7))
    put(img, (np.abs(ell(66, 27, 24, 5.5) - 1) < 0.12) & ((Y > 27) | (r > 1)), (255, 232, 214), 0.85)
    cloud(img, 13, 38, 0.8, (255, 238, 246), (218, 164, 226))
    grass = [(204, 246, 132), (104, 208, 122), (42, 146, 124)]
    rock = [(220, 164, 190), (146, 96, 168), (82, 56, 130)]
    isle(img, 73, 60, 14, 4, 15, grass, rock)
    crystal(img, 70, 57.5, 13, 2.6, -0.1, (190, 255, 255), (92, 210, 250), (48, 122, 214))
    crystal(img, 76, 58, 9, 2.1, 0.22, (255, 214, 255), (240, 132, 236), (164, 70, 200))
    cloud(img, 84, 84, 0.75, (255, 236, 240), (232, 168, 214))
    isle(img, 32, 82, 28, 7, 27, grass, rock)
    # Водопад с края острова уходит в облака.
    fall = (np.abs(X - 51 - 0.6 * np.sin(Y * 0.35)) < 2.3) & (Y > 80) & (Y < 114)
    put(img, fall, np.where(((X + Y * 0.0).astype(int) % 2 == 0)[..., None], (236, 252, 255), (150, 220, 255)), 0.92)
    palm(img, 20, 77, 25, 6, 0.95, (164, 102, 92), (36, 150, 118), (150, 234, 126))
    crystal(img, 36, 76, 17, 3.2, 0.12, (255, 244, 190), (255, 190, 92), (226, 112, 72))
    crystal(img, 42, 77, 10, 2.3, 0.34, (190, 255, 255), (92, 210, 250), (48, 122, 214))
    add(img, glow(37, 67, 13) * 0.22, (255, 200, 130))
    cloud(img, 20, 119, 1.25, (255, 240, 236), (250, 190, 206))
    cloud(img, 64, 121, 1.4, (255, 246, 238), (250, 196, 206))
    return img


def survival():
    img = ramp(Y / 76, [(38, 44, 116), (112, 72, 158), (236, 112, 124), (255, 192, 112)], 13)
    stars(img, 30, 34)
    hz = 72
    add(img, glow(64, hz - 6, 30) * 0.34, (255, 190, 110))
    put(img, ell(64, hz - 5, 11, 11) < 1, ramp((Y - 56) / 18, [(255, 250, 206), (255, 206, 110), (255, 140, 96)], 6))
    cloud(img, 20, 34, 0.75, (250, 150, 160), (146, 82, 158))
    cloud(img, 78, 45, 0.6, (255, 182, 150), (204, 100, 142))
    sea = Y >= hz
    put(img, sea, ramp((Y - hz) / 30, [(250, 152, 124), (126, 94, 172), (40, 92, 160), (24, 62, 128)], 10))
    path = sea & (np.abs(X - 64) < 2.5 + (Y - hz) * 0.36) & (np.sin(Y * 2.4 + np.sin(X * 0.5) * 1.4) > 0.1)
    put(img, path, (255, 220, 146), 0.85)
    wave = sea & (np.sin(X * 0.42 + Y * Y * 0.05) > 0.93)
    put(img, wave, (188, 166, 214), 0.5)
    # Дальний остров и берег.
    put(img, (Y < hz + 0.5) & (Y > hz - 6 * np.exp(-((X - 16) / 12) ** 2)) & (X < 36), (74, 54, 122))
    shore = 98 + 4.5 * np.sin(X * 0.055 + 0.7) - 8 * np.exp(-((X - 24) / 24) ** 2)
    put(img, Y > shore - 2.2, (236, 226, 230), 0.8)
    put(img, Y > shore, ramp((Y - shore) / 30 + 0.12, [(255, 212, 150), (222, 146, 120), (140, 82, 112)], 8))
    palm(img, 13, 98, 46, 12, 1.5, (112, 66, 66), (30, 82, 84), (110, 160, 84))
    # Костёр.
    fx, fy = 50, 110
    add(img, glow(fx, fy - 3, 22) * 0.42 * (Y > shore - 2), (255, 160, 70))
    put(img, seg(fx - 7, fy + 2, fx + 6, fy - 1, 1.4), (92, 50, 48))
    put(img, seg(fx - 6, fy - 1, fx + 7, fy + 2, 1.4), (122, 68, 54))
    for r, c in [(1.0, (255, 112, 48)), (0.68, (255, 184, 66)), (0.38, (255, 248, 190))]:
        t = np.clip((fy - Y) / (16 * r), 0, 1)
        half = 5.2 * r * np.sqrt(np.clip(t, 0, 1) + 0.12) * (1 - t) * 1.75
        put(img, (Y <= fy) & (t < 1) & (np.abs(X - fx - 1.3 * np.sin(t * 5) * t) < half), c)
    for x, y in [(46, 91), (54, 87), (51, 81), (57, 95), (45, 84)]:
        img[y, x] = (255, 208, 120)
    # Палатка.
    u = (X - 77) / 14
    top = 92 + np.abs(u) * 20
    tent = (np.abs(u) < 1) & (Y > top) & (Y < 112)
    put(img, tent, ramp((X - 63) / 28, [(255, 198, 132), (204, 100, 102), (112, 56, 108)], 6))
    put(img, tent & (np.abs(X - 74) < (Y - 96) * 0.28), (66, 34, 74))
    return img


def hardcore():
    img = ramp(np.hypot(X - 46, (Y - 60) * 0.86) / 62, [(238, 74, 62), (164, 26, 48), (78, 14, 44), (24, 8, 28)], 13)
    # Дальние своды.
    far = (Y < 20 + 7 * np.sin(X * 0.13 + 1) + 9 * np.exp(-((X - 62) / 5) ** 2) + 12 * np.exp(-((X - 26) / 4) ** 2)) | (np.abs(X - 46) > 38 - 6 * np.sin(Y * 0.09))
    put(img, far, (66, 14, 42))
    red = ((255, 150, 122), (232, 36, 48), (128, 8, 34))
    deep = ((206, 60, 66), (150, 16, 40), (80, 6, 30))
    for a in [(22, 98, 48, 5, 0.10), (70, 98, 54, 5.5, -0.10), (33, 98, 30, 4, -0.16)]:
        crystal(img, *a, *deep)
    add(img, glow(47, 64, 22) * 0.30, (255, 90, 60))
    for a in [(47, 102, 66, 8, 0.02), (59, 103, 40, 5, 0.24), (37, 103, 34, 4.5, -0.28), (66, 104, 22, 3.6, 0.4)]:
        crystal(img, *a, *red)
    # Ближние своды и пол — почти чёрный силуэт.
    near = Y < 8 + 4 * np.sin(X * 0.21) + 15 * np.exp(-((X - 12) / 5) ** 2) + 21 * np.exp(-((X - 81) / 4.5) ** 2) + 8 * np.exp(-((X - 48) / 3) ** 2)
    side = (X < 7 + 3 * np.sin(Y * 0.16)) | (X > 86 + 3 * np.sin(Y * 0.13 + 2))
    floor = Y > 101 + 2.6 * np.sin(X * 0.17 + 1) - 6 * np.exp(-((X - 80) / 12) ** 2)
    put(img, near | side, (18, 7, 24))
    put(img, floor, ramp((Y - 99) / 14, [(96, 18, 42), (36, 10, 32), (16, 6, 22)], 6))
    # Маленький шахтёр с фонарём на краю.
    mx, my = 27, 103
    add(img, glow(mx + 8, my - 7, 13) * 0.55, (255, 180, 90))
    dark = (14, 6, 20)
    put(img, seg(mx - 1.5, my, mx - 0.8, my - 6, 1.2), dark)
    put(img, seg(mx + 1.8, my, mx + 0.8, my - 6, 1.2), dark)
    put(img, seg(mx, my - 6, mx, my - 11, 2.5), dark)
    put(img, np.hypot(X - mx, Y - my + 15) < 2.7, dark)
    put(img, seg(mx, my - 10, mx + 6.5, my - 9, 0.8), dark)
    put(img, np.hypot(X - mx - 7.5, Y - my + 6.5) < 1.9, (255, 238, 170))
    for _ in range(26):
        x, y = rng.integers(10, 82), rng.integers(30, 100)
        img[y, x] = (255, 150 + rng.integers(0, 70), 96)
    return img


if __name__ == "__main__":
    view = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    sheet = []
    for name, f in [("survival", survival), ("creative", creative), ("hardcore", hardcore)]:
        im = Image.fromarray(np.clip(f(), 0, 255).astype(np.uint8), "RGB")
        im.save(OUT / f"mode_{name}.png", optimize=True)
        sheet.append(im.resize((W * 5, H * 5), Image.NEAREST))
    if view:
        s = Image.new("RGB", (W * 15 + 40, H * 5), (30, 30, 50))
        for i, im in enumerate(sheet):
            s.paste(im, (i * (W * 5 + 20), 0))
        s.save(view / "mode_cards.png")
