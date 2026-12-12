"""Пиксельные картинки скинов окон станций -> assets/ui/*.png (python tools/build_ui_skins.py).

Рисуется в пикселях рисунка, потом каждый пиксель -> 2x2 (как skin::PX в игре), фильтр Nearest.
Рамки режутся в игре на 9 частей (TextureSlicer): border в skins.ron = BORDER*2.
Лист проверки: target/ui_sheets/skins.png.
"""

import math
import os
import random

from PIL import Image, ImageDraw

ROOT = os.path.join(os.path.dirname(__file__), "..")
OUT = os.path.join(ROOT, "assets", "ui")
PX = 2


def hx(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) + (255,)


# Палитра (та же, что у иконок: assets/icons_src/palette.txt).
WD, WS, WB, WL, WH = hx("4a2f0a"), hx("7e5610"), hx("a07923"), hx("d5b861"), hx("ecd79a")
SD, SS, SB, SL = hx("3e434c"), hx("5f6672"), hx("8a919c"), hx("b9c0ca")
ID, IB, IL, WHITE = hx("1e293b"), hx("64748b"), hx("cbd5e1"), hx("ffffff")
INK = hx("120e0a")
CLEAR = (0, 0, 0, 0)


class Cv:
    def __init__(self, w, h, fill=CLEAR):
        self.w, self.h = w, h
        self.im = Image.new("RGBA", (w, h), fill)

    def set(self, x, y, c):
        if 0 <= x < self.w and 0 <= y < self.h:
            self.im.putpixel((x, y), c)

    def get(self, x, y):
        return self.im.getpixel((x, y))

    def rect(self, x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.set(x, y, c)

    def outline(self, c=INK):
        """Обводка 1 px вокруг непрозрачного (по 4 соседям)."""
        src = self.im.copy()
        for y in range(self.h):
            for x in range(self.w):
                if src.getpixel((x, y))[3]:
                    continue
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    xx, yy = x + dx, y + dy
                    if 0 <= xx < self.w and 0 <= yy < self.h and src.getpixel((xx, yy))[3]:
                        self.im.putpixel((x, y), c)
                        break

    def save(self, name):
        os.makedirs(OUT, exist_ok=True)
        big = self.im.resize((self.w * PX, self.h * PX), Image.NEAREST)
        big.save(os.path.join(OUT, name))
        return big


def lift(c, k):
    return tuple(max(0, min(255, v + k)) for v in c[:3]) + (c[3],)


def grain(x, y, period=7, phase=0):
    """Волнистое волокно: True — тёмная полоса (два тона, как дерево мира)."""
    wave = math.sin((x + phase) * 0.55) * 1.3 + math.sin((x + phase) * 0.21) * 0.8
    return int(y + wave) % period == 0


BORDER = 14
N = 48


def frame_bevel(cv, lit, dark, depth=1):
    """Светлая кромка сверху-слева и тень снизу-справа по внешнему краю рамки + обводка."""
    for i in range(depth):
        for x in range(i, cv.w - i):
            cv.set(x, i, lit)
            cv.set(x, cv.h - 1 - i, dark)
        for y in range(i, cv.h - i):
            cv.set(i, y, lit)
            cv.set(cv.w - 1 - i, y, dark)


def inner_edge(cv, b, c_dark, c_lit):
    """Внутренний край рамки: тень сверху-слева (рамка выше середины), блик снизу-справа."""
    for x in range(b - 1, cv.w - b + 1):
        cv.set(x, b - 1, c_dark)
        cv.set(x, cv.h - b, c_lit)
    for y in range(b - 1, cv.h - b + 1):
        cv.set(b - 1, y, c_dark)
        cv.set(cv.w - b, y, c_lit)


def screw(cv, x, y):
    cv.rect(x, y, x + 2, y + 2, IB)
    cv.set(x, y, IL)
    cv.set(x + 2, y + 2, ID)
    cv.set(x + 1, y + 1, ID)


def nail(cv, x, y):
    cv.set(x, y, IL)
    cv.set(x + 1, y, IB)
    cv.set(x, y + 1, IB)
    cv.set(x + 1, y + 1, ID)


# ---------------- Верстак ----------------

def workbench_panel():
    cv = Cv(N, N)
    for y in range(N):
        for x in range(N):
            in_frame = x < BORDER or y < BORDER or x >= N - BORDER or y >= N - BORDER
            if in_frame:
                # Доски рамки: сверху/снизу — горизонтальные, слева/справа — вертикальные.
                horiz = (y < BORDER or y >= N - BORDER) and BORDER <= x < N - BORDER or (x < BORDER or x >= N - BORDER) is False
                vertical = (x < BORDER or x >= N - BORDER) and BORDER <= y < N - BORDER
                if vertical:
                    c = WS if grain(y, x, 7, 3) else WB
                    if x % 7 == 0:
                        c = WD
                else:
                    c = WS if grain(x, y, 7) else WB
                    if y % 7 == 0:
                        c = WD
                _ = horiz
            else:
                # Столешница посередине: тёмный дуб, плитка 20x20 (бесшовно повторяется).
                lx, ly = (x - BORDER) % 20, (y - BORDER) % 20
                c = hx("5e3d10") if grain(lx, ly, 5, 2) else hx("6e4815")
                if ly % 10 == 0:
                    c = hx("3f290b")
            cv.set(x, y, c)
    # Угловые квадраты рамки (скос досок) — светлее по диагонали.
    for (cx, cy) in ((0, 0), (N - BORDER, 0), (0, N - BORDER), (N - BORDER, N - BORDER)):
        for i in range(BORDER):
            cv.set(cx + i, cy + i, WD)
    frame_bevel(cv, WH, WD)
    cv.set(0, 0, CLEAR)
    cv.set(N - 1, 0, CLEAR)
    cv.set(0, N - 1, CLEAR)
    cv.set(N - 1, N - 1, CLEAR)
    inner_edge(cv, BORDER, hx("2a1a06"), WL)
    # Шурупы в углах и гвоздики по краям угловых частей.
    for (x, y) in ((4, 4), (N - 7, 4), (4, N - 7), (N - 7, N - 7)):
        screw(cv, x, y)
    for (x, y) in ((10, 3), (3, 10), (N - 11, 3), (N - 4, 10), (10, N - 4), (3, N - 11), (N - 11, N - 4), (N - 4, N - 11)):
        nail(cv, x, y)
    return cv


def workbench_pad():
    """Подложка под списком: пергамент на кожаной окантовке со строчкой (9 частей, край 6)."""
    n = 24
    cv = Cv(n, n)
    rnd = random.Random(4)
    for y in range(n):
        for x in range(n):
            edge = min(x, y, n - 1 - x, n - 1 - y)
            if edge < 6:
                c = hx("6b3f1f") if edge > 0 else hx("3a2010")
                if edge == 3 and (x + y) % 3 == 0:
                    c = hx("d9b26b")  # строчка
                if edge == 1:
                    c = hx("8a5530")
            else:
                c = hx("e9d9b0")
                r = rnd.random()
                if r < 0.08:
                    c = hx("d8c393")
                elif r < 0.11:
                    c = hx("f4e8c8")
            cv.set(x, y, c)
    for (x, y) in ((0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)):
        cv.set(x, y, CLEAR)
    return cv


def hammer():
    cv = Cv(22, 10)
    cv.rect(1, 1, 6, 6, IB)
    cv.rect(1, 1, 6, 1, IL)
    cv.rect(1, 1, 1, 6, IL)
    cv.rect(6, 2, 6, 6, ID)
    cv.rect(0, 2, 0, 4, IB)
    cv.rect(7, 3, 20, 4, WB)
    cv.rect(7, 3, 20, 3, WL)
    cv.rect(17, 3, 20, 4, WS)
    cv.outline()
    return cv


def knife():
    cv = Cv(20, 6)
    cv.rect(1, 2, 11, 3, IL)
    cv.rect(1, 3, 11, 3, IB)
    cv.set(0, 3, IB)
    cv.set(1, 2, WHITE)
    cv.rect(12, 1, 18, 4, WB)
    cv.rect(12, 1, 18, 1, WL)
    cv.rect(12, 4, 18, 4, WS)
    cv.set(14, 2, IL)
    cv.set(16, 2, IL)
    cv.outline()
    return cv


def pencil():
    cv = Cv(16, 5)
    cv.rect(3, 1, 13, 3, hx("f2c14e"))
    cv.rect(3, 1, 13, 1, hx("fbe08a"))
    cv.rect(3, 3, 13, 3, hx("c48a1c"))
    cv.rect(1, 2, 2, 2, hx("e0b48a"))
    cv.set(0, 2, SD)
    cv.rect(14, 1, 14, 3, IB)
    cv.outline()
    return cv


def nails():
    cv = Cv(8, 7)
    for (x, y) in ((1, 1), (4, 3)):
        cv.rect(x, y, x + 2, y, IL)
        cv.rect(x + 1, y + 1, x + 1, y + 3, IB)
    cv.outline()
    return cv


# ---------------- Печь ----------------

def furnace_panel():
    cv = Cv(N, N)
    rnd = random.Random(7)
    for y in range(N):
        for x in range(N):
            in_frame = x < BORDER or y < BORDER or x >= N - BORDER or y >= N - BORDER
            if in_frame:
                row = y // 5
                off = 4 if row % 2 else 0
                bx = (x + off) % 8
                by = y % 5
                if by == 4 or bx == 7:
                    c = SD  # шов
                else:
                    c = SB
                    if by == 0 or bx == 0:
                        c = SL  # светлая кромка кирпича
                    elif by == 3 or bx == 6:
                        c = SS
                    elif rnd.random() < 0.08:
                        c = lift(SB, -10)
            else:
                lx, ly = (x - BORDER) % 20, (y - BORDER) % 20
                c = hx("16171b")
                if (lx * 7 + ly * 13) % 23 == 0:
                    c = hx("1d1e23")
            cv.set(x, y, c)
    frame_bevel(cv, hx("d6dbe2"), hx("2b2f36"))
    for (x, y) in ((0, 0), (N - 1, 0), (0, N - 1), (N - 1, N - 1)):
        cv.set(x, y, CLEAR)
    inner_edge(cv, BORDER, hx("0c0d10"), SS)
    return cv


def coals():
    """Полоса углей (повторяется по ширине): тёмные куски с раскалёнными трещинами."""
    w, h = 32, 9
    cv = Cv(w, h)
    rnd = random.Random(11)
    for y in range(h):
        for x in range(w):
            lump = (math.sin(x * 0.9) + math.sin(x * 0.37 + 1.3)) * 1.2
            top = 2 + int(lump)
            if y < top:
                continue
            c = hx("2e3036") if (x + y) % 5 else hx("1c1d21")
            if rnd.random() < 0.22:
                c = hx("e8603a")
            if rnd.random() < 0.07:
                c = hx("ffb347")
            if y == top:
                c = hx("5b5e66") if rnd.random() < 0.5 else hx("e8603a")
            cv.set(x, y, c)
    return cv


def flame(frame):
    """Кадр пламени (повторяется по ширине): языки разной высоты, ядро светлее."""
    w, h = 32, 16
    cv = Cv(w, h)
    for x in range(w):
        t = frame / 6.0 * math.tau
        tall = 6 + 4 * math.sin(x * 0.55 + t) + 3 * math.sin(x * 1.3 - t * 2) + 2 * math.sin(x * 0.2 + t)
        tall = max(2, min(h - 1, int(tall)))
        for k in range(tall):
            y = h - 1 - k
            f = k / tall
            if f < 0.35:
                c = hx("fde68a") if (x + frame) % 3 else hx("ffb347")
            elif f < 0.6:
                c = hx("ffb347")
            elif f < 0.85:
                c = hx("e8603a")
            else:
                c = hx("7a2e1c")
            cv.set(x, y, c)
    return cv


def glow():
    """Тёплое свечение низа окна: 4 ступени прозрачности (без плавного градиента)."""
    cv = Cv(4, 24)
    for y in range(24):
        a = [10, 22, 38, 60][min(3, y // 6)]
        for x in range(4):
            cv.set(x, y, (255, 140, 60, a))
    return cv


# ---------------- Сундук ----------------

def chest_panel():
    cv = Cv(N, N)
    for y in range(N):
        for x in range(N):
            in_frame = x < BORDER or y < BORDER or x >= N - BORDER or y >= N - BORDER
            if in_frame:
                c = WD if grain(x, y, 6, 5) else WS
                if y % 6 == 5:
                    c = hx("2a1a06")
            else:
                # Бархат внутри: тёмно-бордовый с ромбиками, плитка 20x20.
                lx, ly = (x - BORDER) % 20, (y - BORDER) % 20
                d = (abs(lx - 10) + abs(ly - 10)) % 10
                c = hx("3a0e1c") if d else hx("4e1628")
            cv.set(x, y, c)
    frame_bevel(cv, hx("b08a4a"), hx("1e1206"))
    for (x, y) in ((0, 0), (N - 1, 0), (0, N - 1), (N - 1, N - 1)):
        cv.set(x, y, CLEAR)
    inner_edge(cv, BORDER, hx("170a04"), WB)
    # Кованые уголки с заклёпками.
    for (cx, cy, sx, sy) in ((1, 1, 1, 1), (N - 2, 1, -1, 1), (1, N - 2, 1, -1), (N - 2, N - 2, -1, -1)):
        for i in range(11):
            for j in range(3):
                cv.set(cx + sx * i, cy + sy * j, IB if j else IL)
                cv.set(cx + sx * j, cy + sy * i, IB if j else IL)
        for (i, j) in ((2, 1), (8, 1), (1, 8)):
            cv.set(cx + sx * i, cy + sy * j, ID)
    # Кованые полосы по бокам (середина краёв повторяется плиткой).
    for y in range(BORDER, N - BORDER):
        for x in (5, 6, N - 7, N - 6):
            cv.set(x, y, IB if x in (6, N - 6) else IL)
        if y % 6 == 2:
            cv.set(5, y, ID)
            cv.set(N - 6, y, ID)
    return cv


def anvil_panel():
    """Кованое железо: тёмные плиты с заклёпками, внутри вороньё железо со следами молота."""
    cv = Cv(N, N)
    for y in range(N):
        for x in range(N):
            if x < BORDER or y < BORDER or x >= N - BORDER or y >= N - BORDER:
                c = hx("4a4e57") if (x * 7 + y * 13) % 11 else hx("555a64")
                if y < 4:
                    c = hx("8b919c")  # наклёпанная верхняя площадка
                elif y < 6:
                    c = hx("6a707b")
            else:
                lx, ly = (x - BORDER) % 20, (y - BORDER) % 20
                c = hx("2b2e35")
                # Вмятины от молота — тёмный ромб со светлым нижним краем.
                for (mx, my) in ((5, 5), (15, 14)):
                    d = abs(lx - mx) + abs(ly - my)
                    if d < 4:
                        c = hx("24272d")
                    elif d == 4 and ly > my:
                        c = hx("363a42")
            cv.set(x, y, c)
    frame_bevel(cv, hx("b9c0ca"), hx("15161a"))
    for (x, y) in ((0, 0), (N - 1, 0), (0, N - 1), (N - 1, N - 1)):
        cv.set(x, y, CLEAR)
    inner_edge(cv, BORDER, hx("101114"), hx("6a707b"))
    for (x, y) in ((6, 8), (N - 9, 8), (6, N - 9), (N - 9, N - 9)):
        screw(cv, x, y)
    return cv


def anvil_horn():
    """Конусный рог слева от окна: кончик влево и чуть вверх, свет сверху."""
    w, h = 38, 28
    cv = Cv(w, h)
    for x in range(1, w):
        t = x / (w - 1)
        top = round(3 - 2 * t)
        half = 1 + t ** 0.75 * 23
        bot = min(h - 2, round(top + half))
        for y in range(top, bot + 1):
            k = (y - top) / max(1, bot - top)
            c = hx("b9c0ca") if k < 0.1 else hx("8b919c") if k < 0.25 else hx("5f6672") if k < 0.5 else hx("4a4e57") if k < 0.78 else hx("2f3238")
            if k > 0.25 and (x * 5 + y * 11) % 17 == 0:
                c = lift(c, 10)
            cv.set(x, y, c)
    cv.outline()
    return cv


def chest_lid():
    """Открытая крышка над окном: изнанка досок, кромка, кованые полосы по краям (режется на 3)."""
    w, h = 48, 14
    cv = Cv(w, h)
    for y in range(h):
        for x in range(w):
            c = WS if grain(x, y, 5, 1) else WB
            if y >= h - 3:
                c = WD
            if y == 0:
                c = WL
            cv.set(x, y, c)
    for x0 in (3, w - 7):
        cv.rect(x0, 0, x0 + 3, h - 1, IB)
        cv.rect(x0, 0, x0, h - 1, IL)
        cv.set(x0 + 1, 4, ID)
        cv.set(x0 + 1, 9, ID)
    for x in range(w):
        cv.set(x, h - 1, hx("1e1206"))
    cv.set(0, 0, CLEAR)
    cv.set(w - 1, 0, CLEAR)
    return cv


def latch():
    cv = Cv(12, 16)
    for y in range(15):
        half = 5 if y < 10 else 5 - (y - 9)
        for x in range(6 - half, 6 + half):
            c = hx("fde68a") if (x == 6 - half or y == 0) else (hx("b45309") if (x == 5 + half or y == 14) else hx("f59e0b"))
            cv.set(x, y, c)
    for (dx, dy) in ((5, 5), (6, 5), (5, 6), (6, 6), (4, 6), (7, 6), (5, 7), (6, 7), (5, 8), (6, 8), (5, 9), (6, 9)):
        cv.set(dx, dy, INK)
    cv.set(3, 2, hx("b45309"))
    cv.set(8, 2, hx("b45309"))
    cv.outline()
    return cv


# ---------------- Общие ----------------

def title_plate():
    w, h = 24, 14
    cv = Cv(w, h)
    cv.rect(0, 0, w - 1, h - 1, hx("2c3038"))
    frame_bevel(cv, hx("8a919c"), hx("16181d"))
    cv.rect(2, 2, w - 3, 2, hx("3b4048"))
    for (x, y) in ((2, 2), (w - 3, 2), (2, h - 3), (w - 3, h - 3)):
        cv.set(x, y, IL)
    for (x, y) in ((0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)):
        cv.set(x, y, CLEAR)
    return cv


def row(kind):
    n = 16
    cv = Cv(n, n)
    base = {"normal": hx("1c1e24"), "hover": hx("2a2e37"), "selected": hx("2a2e37")}[kind]
    rim = {"normal": hx("3b4048"), "hover": hx("e4d6b0"), "selected": hx("f59e0b")}[kind]
    cv.rect(0, 0, n - 1, n - 1, base)
    for i in range(n):
        cv.set(i, 0, rim)
        cv.set(0, i, rim)
        cv.set(i, n - 1, lift(rim, -50))
        cv.set(n - 1, i, lift(rim, -50))
    cv.rect(1, 1, n - 2, 1, hx("111217"))
    for (x, y) in ((0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)):
        cv.set(x, y, CLEAR)
    return cv


def scroll_track():
    cv = Cv(6, 16)
    cv.rect(0, 0, 5, 15, hx("111217"))
    cv.rect(0, 0, 0, 15, hx("2c3038"))
    cv.rect(5, 0, 5, 15, hx("3b4048"))
    return cv


def scroll_thumb():
    cv = Cv(6, 10)
    cv.rect(0, 0, 5, 9, hx("6b7280"))
    cv.rect(0, 0, 5, 0, hx("b9c0ca"))
    cv.rect(0, 0, 0, 9, hx("b9c0ca"))
    cv.rect(5, 1, 5, 9, hx("3b4048"))
    cv.rect(1, 9, 5, 9, hx("3b4048"))
    cv.rect(2, 4, 3, 4, hx("3b4048"))
    cv.rect(2, 6, 3, 6, hx("3b4048"))
    return cv


def close_button(hover):
    n = 11
    cv = Cv(n, n)
    cv.rect(0, 0, n - 1, n - 1, hx("b91c1c") if hover else hx("7f1d1d"))
    frame_bevel(cv, hx("f87171") if hover else hx("dc2626"), hx("450a0a"))
    for i in range(3, n - 3):
        cv.set(i, i, WHITE)
        cv.set(n - 1 - i, i, WHITE)
    for (x, y) in ((0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)):
        cv.set(x, y, CLEAR)
    return cv


def main():
    items = {
        "workbench_panel.png": workbench_panel(),
        "workbench_pad.png": workbench_pad(),
        "deco_hammer.png": hammer(),
        "deco_knife.png": knife(),
        "deco_pencil.png": pencil(),
        "deco_nails.png": nails(),
        "furnace_panel.png": furnace_panel(),
        "furnace_coals.png": coals(),
        "furnace_glow.png": glow(),
        "chest_panel.png": chest_panel(),
        "anvil_panel.png": anvil_panel(),
        "anvil_horn.png": anvil_horn(),
        "chest_lid.png": chest_lid(),
        "chest_latch.png": latch(),
        "title_plate.png": title_plate(),
        "row_normal.png": row("normal"),
        "row_hover.png": row("hover"),
        "row_selected.png": row("selected"),
        "scroll_track.png": scroll_track(),
        "scroll_thumb.png": scroll_thumb(),
        "close.png": close_button(False),
        "close_hover.png": close_button(True),
    }
    for f in range(6):
        items[f"furnace_fire_{f}.png"] = flame(f)
    bigs = [(n, cv.save(n)) for n, cv in items.items()]
    # Лист проверки x3 (поверх x2 в файлах).
    sheet = Image.new("RGB", (1200, 900), (40, 40, 48))
    d = ImageDraw.Draw(sheet)
    x, y, rowh = 8, 8, 0
    for n, im in bigs:
        im3 = im.resize((im.width * 3 // 2 * 2, im.height * 3 // 2 * 2), Image.NEAREST)
        if x + im3.width > 1190:
            x, y = 8, y + rowh + 22
            rowh = 0
        sheet.paste(im3, (x, y + 14), im3)
        d.text((x, y), n[:-4], fill=(220, 220, 220))
        x += max(im3.width, 90) + 10
        rowh = max(rowh, im3.height)
    os.makedirs(os.path.join(ROOT, "target", "ui_sheets"), exist_ok=True)
    sheet.save(os.path.join(ROOT, "target", "ui_sheets", "skins.png"))
    print("ui skins:", len(items))


if __name__ == "__main__":
    main()
