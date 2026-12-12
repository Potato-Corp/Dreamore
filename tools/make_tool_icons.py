"""Пиксельные иконки инструментов 24x24 (глобальная переделка визуала, 2026-11-21).

Правила промпта пользователя: только ближайший пиксель (без сглаживания), чёткий контур
1 px цвета #090a0d вокруг силуэта, ясная светотень (свет сверху-слева). Цвета — из промпта.
Файлы: assets/textures/icons/<id>.png (id — Item::id в items.rs), игра берёт PNG вместо
иконки из кода. Лист для проверки: shots/tool_icons.png (крупно, на фоне ячейки хотбара).

Запуск из папки проекта:  python tools/make_tool_icons.py
"""

import math
import os

from PIL import Image

N = 24
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "assets", "textures", "icons")
SHOTS = os.path.join(HERE, "..", "shots")
OUTLINE = (0x09, 0x0A, 0x0D)


def hx(s):
    s = s.lstrip("#")
    return tuple(int(s[i:i + 2], 16) for i in (0, 2, 4))


class Icon:
    def __init__(self):
        self.px = [[None] * N for _ in range(N)]

    def set(self, x, y, c):
        if 0 <= x < N and 0 <= y < N:
            self.px[y][x] = hx(c) if isinstance(c, str) else c

    def get(self, x, y):
        if 0 <= x < N and 0 <= y < N:
            return self.px[y][x]
        return None

    def fill(self, f):
        """f(x, y) -> цвет или None для каждой клетки (центр клетки x+0.5, y+0.5)."""
        for y in range(N):
            for x in range(N):
                c = f(x + 0.5, y + 0.5)
                if c is not None:
                    self.set(x, y, c)

    def outline(self):
        add = []
        for y in range(N):
            for x in range(N):
                if self.px[y][x] is None:
                    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        c = self.get(x + dx, y + dy)
                        if c is not None and c != OUTLINE:
                            add.append((x, y))
                            break
        for x, y in add:
            self.px[y][x] = OUTLINE

    def image(self):
        img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
        for y in range(N):
            for x in range(N):
                c = self.px[y][x]
                if c is not None:
                    img.putpixel((x, y), c + (255,))
        return img


def seg_dist(p, a, b):
    """Расстояние от точки до отрезка и параметр t вдоль него."""
    ax, ay = a
    bx, by = b
    px, py = p
    dx, dy = bx - ax, by - ay
    L2 = dx * dx + dy * dy
    t = 0.0 if L2 == 0 else max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / L2))
    qx, qy = ax + dx * t, ay + dy * t
    return math.hypot(px - qx, py - qy), t, (px - qx, py - qy)


def stick(ic, a, b, w, light, dark, ring=None, every=0):
    """Диагональная рукоять толщиной w: верхне-левая половина светлая, нижне-правая тёмная.
    ring — цвет колец через каждые `every` пикселей длины."""
    L = math.hypot(b[0] - a[0], b[1] - a[1])
    nx, ny = -(b[1] - a[1]) / L, (b[0] - a[0]) / L  # нормаль
    # Нормаль, смотрящая вверх-влево — светлая сторона.
    if nx + ny > 0:
        nx, ny = -nx, -ny

    def f(x, y):
        d, t, (ox, oy) = seg_dist((x, y), a, b)
        if d > w / 2:
            return None
        if ring and every and int(t * L) % every == 0 and 0.05 < t < 0.95:
            return ring
        return light if ox * nx + oy * ny > -0.15 else dark

    ic.fill(f)


def inside_poly(x, y, pts):
    c = False
    n = len(pts)
    for i in range(n):
        x1, y1 = pts[i]
        x2, y2 = pts[(i + 1) % n]
        if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
            c = not c
    return c


def edge_dist(x, y, a, b):
    return seg_dist((x, y), a, b)[0]


# ---------- Инструменты ----------

OAK_L, OAK_D = "#78492a", "#4a2c18"


def pickaxe():
    ic = Icon()
    stick(ic, (4.0, 20.5), (14.5, 10.0), 2.2, OAK_L, OAK_D)
    # Изогнутая голова поперёк рукояти: середина выгнута к концу рукояти, концы загнуты вниз.
    c = (13.6, 10.4)
    A = (0.7071, -0.7071)  # к концу рукояти
    P = (0.7071, 0.7071)   # поперёк
    def point(s):
        return (c[0] + P[0] * s * 9.6 + A[0] * (1 - s * s) * 3.6,
                c[1] + P[1] * s * 9.6 + A[1] * (1 - s * s) * 3.6)
    samples = [(-1 + 2 * i / 200) for i in range(201)]
    def f(x, y):
        best = None
        for s in samples:
            px, py = point(s)
            d = math.hypot(x - px, y - py)
            r = 1.9 * (1 - abs(s) ** 1.6) + 0.55
            if d <= r and (best is None or d - r < best[0]):
                best = (d - r, s, (x - px) * A[0] + (y - py) * A[1], r)
        if best is None:
            return None
        _, s, off, r = best
        if off > r * 0.35:
            return "#f8fafc"
        if off < -r * 0.3:
            return "#475569"
        return "#94a3b8"
    ic.fill(f)
    # Втулка на рукояти.
    for (x, y) in [(13, 11), (14, 11), (13, 12), (14, 10)]:
        ic.set(x, y, "#475569")
    ic.outline()
    return ic


def hammer():
    ic = Icon()
    stick(ic, (4.0, 20.5), (13.5, 11.0), 2.2, OAK_L, OAK_D)
    # Тяжёлый боёк поперёк рукояти: прямоугольник по диагонали, светлые торцы.
    c = (14.8, 9.6)
    A = (0.7071, -0.7071)  # вдоль рукояти
    P = (0.7071, 0.7071)   # поперёк
    def f(x, y):
        u = (x - c[0]) * P[0] + (y - c[1]) * P[1]
        v = (x - c[0]) * A[0] + (y - c[1]) * A[1]
        if abs(u) > 7.2 or abs(v) > 3.0:
            return None
        if abs(u) > 6.0:
            return "#f8fafc"
        if v > 1.6:
            return "#cbd5e1"
        if v < -1.6:
            return "#475569"
        return "#94a3b8"
    ic.fill(f)
    ic.outline()
    return ic


def axe():
    ic = Icon()
    stick(ic, (4.0, 21.0), (16.5, 6.5), 2.2, OAK_L, OAK_D)
    # Широкое полотно слева от верха рукояти, кромка — дуга слева.
    top = (14.0, 9.0)
    pts = [(11.5, 4.5), (15.5, 8.5), (11.5, 12.0), (7.5, 14.0), (4.4, 11.5), (3.2, 7.5), (4.2, 3.2), (7.0, 1.6)]
    cx, cy = 3.0, 9.0
    def f(x, y):
        if not inside_poly(x, y, pts):
            return None
        # Кромка: ближе к левому краю (дуга от (8,3.5) через (5,8) до (6,14.5)).
        de = min(edge_dist(x, y, (7.0, 1.6), (4.2, 3.2)), edge_dist(x, y, (4.2, 3.2), (3.2, 7.5)), edge_dist(x, y, (3.2, 7.5), (4.4, 11.5)), edge_dist(x, y, (4.4, 11.5), (7.5, 14.0)))
        if de < 1.3:
            return "#f8fafc"
        dt = min(edge_dist(x, y, (7.0, 1.6), (11.5, 4.5)), edge_dist(x, y, (11.5, 4.5), (15.5, 8.5)))
        if dt < 1.0:
            return "#e2e8f0"
        db = edge_dist(x, y, (11.5, 12.0), (7.5, 14.0))
        if db < 1.4 or (x - 6) + (y - 6) > 12:
            return "#475569"
        return "#94a3b8"
    ic.fill(f)
    # Обух справа от рукояти.
    for (x, y) in [(17, 7), (18, 7), (17, 8), (18, 8), (16, 6)]:
        ic.set(x, y, "#64748b")
    ic.set(18, 6, "#94a3b8")
    ic.outline()
    return ic


def scythe():
    ic = Icon()
    # Короткая рукоять снизу-слева.
    stick(ic, (4.0, 21.0), (10.0, 15.0), 2.4, OAK_L, OAK_D)
    for (x, y) in [(10, 14), (11, 14), (10, 15), (11, 13)]:
        ic.set(x, y, "#64748b")
    # Серп: полумесяц между двумя окружностями.
    c1, r1 = (12.5, 10.5), 8.2
    c2, r2 = (14.0, 12.5), 6.6
    def f(x, y):
        d1 = math.hypot(x - c1[0], y - c1[1])
        d2 = math.hypot(x - c2[0], y - c2[1])
        if d1 > r1 or d2 < r2:
            return None
        ang = math.atan2(y - c1[1], x - c1[0])
        # Открытая часть полумесяца — снизу справа (там рукоять).
        if -0.15 < ang < 1.9:
            return None
        if d2 - r2 < 1.0:
            return "#ffffff"  # внутренняя заточенная кромка
        if r1 - d1 < 1.0 and (y - c1[1]) > 0:
            return "#94a3b8"
        return "#cbd5e1"
    ic.fill(f)
    ic.outline()
    return ic


def sword():
    ic = Icon()
    # Клинок от гарды (9,15) к острию (21,3).
    base, tip = (9.0, 15.0), (20.5, 3.5)
    L = math.hypot(tip[0] - base[0], tip[1] - base[1])
    ux, uy = (tip[0] - base[0]) / L, (tip[1] - base[1]) / L
    nx, ny = -uy, ux  # нормаль
    if nx + ny > 0:
        nx, ny = -nx, -ny  # к верху-левому
    def f(x, y):
        vx, vy = x - base[0], y - base[1]
        t = vx * ux + vy * uy
        s = vx * nx + vy * ny
        if t < -0.3 or t > L + 0.6:
            return None
        half = 1.9 if t < L - 2.5 else 1.9 * max(0.0, (L + 0.6 - t) / 3.1)
        if abs(s) > half:
            return None
        if abs(s) < 0.5:
            return "#ffffff"
        return "#e2e8f0" if s > 0 else "#64748b"
    ic.fill(f)
    # Латунная гарда поперёк.
    stick(ic, (5.5, 11.5), (12.5, 18.5), 2.0, "#f59e0b", "#b45309")
    for (x, y) in [(8, 15), (9, 15), (8, 14)]:
        ic.set(x, y, "#d97706")
    # Кожаная рукоять и латунное навершие.
    stick(ic, (7.6, 16.4), (4.0, 20.0), 2.0, "#7c4a2d", "#4a2a17", ring="#2e1a0e", every=2)
    for (x, y, c) in [(2, 20, "#d97706"), (3, 20, "#f59e0b"), (2, 21, "#b45309"), (3, 21, "#d97706")]:
        ic.set(x, y, c)
    ic.outline()
    return ic


def shovel():
    ic = Icon()
    stick(ic, (6.5, 17.5), (14.5, 9.5), 2.0, OAK_L, OAK_D)
    # D-ручка: петля в нижнем левом углу.
    for (x, y) in [(2, 19), (2, 20), (2, 21), (3, 22), (4, 22), (5, 22), (6, 21), (6, 20), (5, 19), (4, 18), (3, 18), (6, 18), (5, 18)]:
        ic.set(x, y, OAK_L if x + y < 23 else OAK_D)
    # Ковш: скруглённый с тупым остриём, вверх-вправо.
    base = (14.0, 10.0)
    ux, uy = 0.7071, -0.7071
    nx, ny = 0.7071, 0.7071
    def f(x, y):
        vx, vy = x - base[0], y - base[1]
        t = vx * ux + vy * uy
        s = vx * nx + vy * ny
        if t < 0 or t > 9.2:
            return None
        half = 3.4 if t < 5.5 else 3.4 * math.sqrt(max(0.0, 1 - ((t - 5.5) / 3.7) ** 2)) + 0.4
        if abs(s) > half:
            return None
        if t < 1.2:
            return "#64748b"  # горловина
        if s < -half + 1.1 or t > 8.2:
            return "#f8fafc"
        if s > half - 1.1:
            return "#64748b"
        if abs(s) < 0.6 and t < 6.5:
            return "#7b8794"  # ребро ковша
        return "#94a3b8"
    ic.fill(f)
    ic.outline()
    return ic


def rod():
    ic = Icon()
    # Удилище по диагонали, тоньше к концу.
    stick(ic, (3.5, 21.0), (9.0, 15.5), 2.4, "#5e3b22", "#3d2516", ring="#2a170c", every=2)
    stick(ic, (9.0, 15.5), (20.5, 4.0), 1.4, "#8c5d3c", "#6b442a")
    for t in (0.35, 0.7):
        x = 9.0 + (20.5 - 9.0) * t
        y = 15.5 + (4.0 - 15.5) * t
        ic.set(int(x), int(y), "#cbd5e1")
    # Катушка.
    for (x, y, c) in [(8, 18, "#94a3b8"), (9, 18, "#cbd5e1"), (8, 19, "#64748b"), (9, 19, "#94a3b8")]:
        ic.set(x, y, c)
    # Леска с кончика вниз, поплавок и крючок.
    for y in range(5, 15):
        ic.set(21, y, "#cbd5e1")
    for (x, y, c) in [(20, 15, "#ef4444"), (21, 15, "#f87171"), (22, 15, "#ef4444"),
                      (20, 16, "#f8fafc"), (21, 16, "#ffffff"), (22, 16, "#e2e8f0"),
                      (21, 17, "#cbd5e1"), (21, 18, "#94a3b8"), (21, 19, "#94a3b8"),
                      (20, 20, "#94a3b8"), (19, 19, "#64748b")]:
        ic.set(x, y, c)
    ic.outline()
    return ic


def basket():
    ic = Icon()
    W1, W2, W3 = "#8c5d3c", "#6b442a", "#3d2516"
    # Ручка-дуга.
    cx, cy, r = 11.5, 11.0, 7.5
    def handle(x, y):
        d = math.hypot(x - cx, (y - cy) * 1.1)
        if y < cy - 0.5 and r - 1.3 <= d <= r:
            return W1 if d > r - 0.65 else W2
        return None
    ic.fill(handle)
    # Корпус: трапеция, шире вверху; плетение в шашечку, тёмные полосы.
    def body(x, y):
        if y < 12 or y > 21:
            return None
        k = (y - 12) / 9
        half = 9.0 - 2.5 * k
        if abs(x - cx) > half:
            return None
        row = int(y - 12)
        if row in (3, 6):
            return W3
        col = int((x - cx + 20) // 2)
        c = W1 if (col + row // 3) % 2 == 0 else W2
        if x - cx > half - 1.2 or y > 20:
            c = W3 if c == W2 else W2
        return c
    ic.fill(body)
    # Обод сверху с тёмным провалом внутри.
    def rim(x, y):
        dx = (x - cx) / 9.6
        dy = (y - 11.6) / 2.0
        d = dx * dx + dy * dy
        if d > 1.0:
            return None
        if d < 0.55 and y > 10.8:
            return "#1e120a"
        if d < 0.55:
            return W3
        return "#a87148" if y < 11.6 else W2
    ic.fill(rim)
    ic.outline()
    return ic


def earthstaff():
    ic = Icon()
    stick(ic, (3.5, 21.0), (15.0, 9.5), 2.2, OAK_L, OAK_D)
    # Земляной камень в навершии: бурый, светлый блик сверху-слева, зелёные прожилки.
    c = (17.2, 6.8)
    def f(x, y):
        d = math.hypot(x - c[0], y - c[1])
        if d > 4.3:
            return None
        if (int(x) + int(y) * 2) % 5 == 0 and d < 3.2:
            return "#86efac"
        if d < 2.0 and x < c[0] and y < c[1]:
            return "#b08454"
        if x + y < c[0] + c[1]:
            return "#7a5530"
        return "#4a3320"
    ic.fill(f)
    ic.outline()
    return ic


ICONS = {
    "pickaxe": pickaxe,
    "hammer": hammer,
    "axe": axe,
    "scythe": scythe,
    "sword": sword,
    "shovel": shovel,
    "earthstaff": earthstaff,
    "rod": rod,
    "basket": basket,
}


def slot_bg(size):
    """Фон ячейки хотбара для листа проверки (как в skin.rs)."""
    img = Image.new("RGBA", (size, size), hx("#1c1e24") + (255,))
    for i in range(size):
        for j in range(2):
            img.putpixel((i, j), hx("#4a4f59") + (255,))
            img.putpixel((j, i), hx("#4a4f59") + (255,))
            img.putpixel((i, size - 1 - j), hx("#2c3038") + (255,))
            img.putpixel((size - 1 - j, i), hx("#2c3038") + (255,))
    return img


def main():
    os.makedirs(OUT, exist_ok=True)
    os.makedirs(SHOTS, exist_ok=True)
    scale = 10
    cell = 28
    sheet = Image.new("RGBA", (len(ICONS) * cell * scale, cell * scale), (0, 0, 0, 255))
    for i, (name, fn) in enumerate(ICONS.items()):
        img = fn().image()
        img.save(os.path.join(OUT, name + ".png"))
        bg = slot_bg(cell)
        bg.alpha_composite(img, (2, 2))
        sheet.paste(bg.resize((cell * scale, cell * scale), Image.NEAREST), (i * cell * scale, 0))
    sheet.save(os.path.join(SHOTS, "tool_icons.png"))
    print("ok", len(ICONS))


if __name__ == "__main__":
    main()
