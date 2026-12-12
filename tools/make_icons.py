"""Пиксельные иконки ресурсов 16x16 для хотбара (стиль Terraria/Minecraft).

Правила: тёмный контур в 1 пиксель (тёмный оттенок соседнего цвета, не чёрный), 3-4 тона на
материал (блик сверху-слева, свет, основной, тень снизу-справа), прозрачный фон, силуэт почти
на всю сетку. Файлы: assets/textures/icons/<id предмета>.png (id — Item::id в items.rs).

Запуск из папки проекта:  python tools/make_icons.py
"""

import os
import random

from PIL import Image, ImageDraw

N = 16
OUT = os.path.join(os.path.dirname(__file__), "..", "assets", "textures", "icons")


def ramp(hi, light, base, shadow):
    return [hi, light, base, shadow]


WOOD = ramp((222, 170, 104), (186, 128, 70), (146, 94, 50), (98, 60, 32))
BARK = ramp((150, 104, 66), (118, 80, 50), (88, 58, 36), (60, 38, 24))
RING = ramp((240, 204, 140), (220, 178, 112), (196, 150, 88), (160, 116, 64))
STONE = ramp((200, 204, 214), (162, 166, 178), (124, 128, 142), (86, 88, 102))
COAL = ramp((132, 140, 160), (70, 72, 84), (44, 44, 52), (26, 26, 32))
CHAR = ramp((120, 104, 96), (66, 58, 54), (42, 36, 34), (24, 20, 20))
IRON_ORE = ramp((246, 200, 170), (214, 140, 96), (176, 98, 62), (120, 62, 38))
GOLD = ramp((255, 250, 200), (255, 220, 90), (226, 168, 34), (160, 108, 18))
LAPIS = ramp((150, 190, 255), (70, 110, 230), (40, 66, 180), (24, 36, 112))
SILVER = ramp((250, 252, 255), (206, 216, 232), (160, 172, 194), (110, 120, 142))
LEAD = ramp((190, 196, 220), (130, 138, 168), (98, 104, 132), (66, 70, 92))
PYRITE = ramp((255, 246, 190), (230, 196, 100), (190, 150, 60), (128, 96, 32))
# Кристаллы по рисункам пользователя (docs/refs/crystal-*.png).
GEM_GOLD = ramp((255, 248, 200), (255, 222, 96), (236, 176, 24), (176, 120, 10))
RUBY = ramp((255, 150, 150), (240, 60, 66), (196, 24, 36), (130, 12, 24))
MAROON = ramp((170, 70, 90), (128, 30, 52), (98, 18, 38), (66, 8, 24))
EMERALD = ramp((200, 250, 120), (70, 200, 100), (34, 160, 72), (16, 104, 46))
LAPIS_GEM = ramp((200, 210, 255), (110, 124, 240), (62, 74, 210), (34, 42, 150))
LAPIS_PALE = ramp((236, 244, 255), (176, 198, 236), (130, 156, 206), (88, 110, 160))
PALE_ROCK = ramp((246, 246, 248), (214, 214, 218), (180, 180, 186), (130, 130, 136))
DARK_ROCK = ramp((150, 150, 158), (112, 112, 120), (86, 86, 94), (60, 60, 68))
STEEL = ramp((246, 248, 252), (200, 206, 216), (150, 158, 172), (96, 102, 116))
GRASS = ramp((190, 240, 120), (120, 200, 70), (70, 150, 46), (40, 96, 30))
STRAW = ramp((250, 226, 150), (226, 186, 104), (186, 140, 66), (130, 92, 40))
DIRT = ramp((190, 140, 96), (150, 104, 66), (116, 78, 48), (78, 52, 32))
SAND = ramp((255, 244, 206), (244, 222, 160), (222, 192, 124), (180, 148, 88))
GLASS = ramp((240, 255, 255), (180, 236, 246), (120, 200, 222), (70, 140, 170))
BRICK = ramp((240, 150, 120), (204, 104, 76), (164, 72, 52), (110, 44, 34))
ROPE = ramp((246, 214, 150), (218, 176, 108), (178, 134, 72), (124, 88, 44))


class Icon:
    def __init__(self):
        self.px = [[None] * N for _ in range(N)]

    def mask(self, draw_fn):
        """Маска из рисования PIL (полигон, эллипс...) без сглаживания."""
        m = Image.new("1", (N, N), 0)
        draw_fn(ImageDraw.Draw(m))
        return {(x, y) for y in range(N) for x in range(N) if m.getpixel((x, y))}

    def paint(self, cells, r, tone=None):
        """Закрасить клетки материалом: блик и свет у верхнего-левого края силуэта, тень у нижнего-правого."""
        for (x, y) in cells:
            if tone is not None:
                k = tone(x, y)
            else:
                up = (x, y - 1) not in cells
                left = (x - 1, y) not in cells
                down = (x, y + 1) not in cells
                right = (x + 1, y) not in cells
                if (up and left):
                    k = 0
                elif up or left:
                    k = 1
                elif down or right:
                    k = 3
                else:
                    k = 2
            self.px[y][x] = r[max(0, min(3, k))]

    def put(self, x, y, c):
        if 0 <= x < N and 0 <= y < N:
            self.px[y][x] = c

    def outline(self):
        """Контур: пустая клетка рядом с закрашенной — очень тёмный оттенок соседа."""
        add = {}
        for y in range(N):
            for x in range(N):
                if self.px[y][x] is not None:
                    continue
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < N and 0 <= ny < N and self.px[ny][nx] is not None:
                        c = self.px[ny][nx]
                        add[(x, y)] = tuple(int(v * 0.28) + 6 for v in c[:3])
                        break
        for (x, y), c in add.items():
            self.px[y][x] = c

    def save(self, name):
        img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
        for y in range(N):
            for x in range(N):
                c = self.px[y][x]
                if c is not None:
                    a = c[3] if len(c) == 4 else 255
                    img.putpixel((x, y), (c[0], c[1], c[2], a))
        img.save(os.path.join(OUT, name + ".png"))


def rock_shape(icon, seed):
    """Булыжник с гранями: многоугольник почти на всю клетку."""
    rnd = random.Random(seed)
    pts = [(2, 9), (4, 4), (8, 2), (12, 3), (14, 7), (13, 12), (8, 14), (3, 13)]
    pts = [(x + rnd.randint(-1, 0), y + rnd.randint(0, 1)) for x, y in pts]
    return icon.mask(lambda d: d.polygon(pts, fill=1))


def faceted(cells, r):
    """Тона по граням: диагональ делит камень на светлую верхнюю и тёмную нижнюю грани."""
    def tone(x, y):
        up = (x, y - 1) not in cells or (x - 1, y) not in cells
        if up:
            return 0 if x + y < 14 else 1
        if (x, y + 1) not in cells or (x + 1, y) not in cells:
            return 3
        return 1 if x + y < 13 else 2
    return tone


def stone(seed=1, r=STONE, cracks=True):
    ic = Icon()
    cells = rock_shape(ic, seed)
    ic.paint(cells, r, faceted(cells, r))
    if cracks:
        for (x, y) in [(6, 7), (7, 8), (8, 8), (9, 9), (10, 6), (11, 6)]:
            if (x, y) in cells:
                ic.put(x, y, r[3])
    return ic, cells


def ore(r, seed, spots):
    ic, cells = stone(seed, STONE, cracks=False)
    for (x, y) in spots:
        for (dx, dy, k) in ((0, 0, 1), (1, 0, 2), (0, 1, 2), (1, 1, 3), (-1, 0, 1), (0, -1, 1)):
            if (x + dx, y + dy) in cells:
                ic.put(x + dx, y + dy, r[k])
        ic.put(x, y, r[0])
    return ic


def ingot(r):
    ic = Icon()
    top = ic.mask(lambda d: d.polygon([(2, 8), (11, 8), (14, 5), (5, 5)], fill=1))
    front = ic.mask(lambda d: d.rectangle([2, 9, 11, 12], fill=1))
    side = ic.mask(lambda d: d.polygon([(12, 9), (14, 6), (14, 9), (12, 12)], fill=1))
    ic.paint(top, r, lambda x, y: 1)
    ic.paint(front, r, lambda x, y: 2)
    ic.paint(side, r, lambda x, y: 3)
    # Блик по верхнему ребру.
    for x in range(5, 12):
        ic.put(x, 5, r[0])
    for x in range(3, 8):
        ic.put(x, 9, r[1])
    return ic


def wood():
    ic = Icon()
    body = ic.mask(lambda d: d.rectangle([1, 5, 10, 12], fill=1))
    ic.paint(body, BARK, lambda x, y: 0 if y == 5 else (3 if y == 12 else (1 if (x + y * 2) % 5 == 0 else 2)))
    end = ic.mask(lambda d: d.ellipse([8, 4, 14, 13], fill=1))
    def rings(x, y):
        dx, dy = x - 11, (y - 8.5) * 0.75
        d = (dx * dx + dy * dy) ** 0.5
        if d > 2.6:
            return 3
        return 0 if int(d * 1.5) % 2 == 0 else 2
    ic.paint(end, RING, rings)
    return ic


def coal(r=COAL, seed=7):
    ic, cells = stone(seed, r, cracks=False)
    # Блестящие сколы.
    for (x, y) in [(5, 5), (6, 5), (9, 4), (4, 9), (10, 8), (11, 9)]:
        if (x, y) in cells:
            ic.put(x, y, r[0])
    return ic


def fiber():
    ic = Icon()
    cells = set()
    strands = [(8, 14, 3, 2), (8, 14, 6, 1), (8, 14, 9, 1), (8, 14, 12, 2), (8, 14, 14, 5), (8, 14, 1, 6)]
    for (x0, y0, x1, y1) in strands:
        steps = max(abs(x1 - x0), abs(y1 - y0))
        for i in range(steps + 1):
            x = round(x0 + (x1 - x0) * i / steps)
            y = round(y0 + (y1 - y0) * i / steps)
            cells.add((x, y))
            if i % 2 == 0:
                cells.add((x + 1, y))
    ic.paint(cells, GRASS, lambda x, y: 0 if y < 4 else (1 if y < 8 else 2))
    band = ic.mask(lambda d: d.rectangle([6, 10, 10, 11], fill=1))
    ic.paint(band, STRAW, lambda x, y: 1 if y == 10 else 3)
    return ic


def mound(r, seed, dots):
    ic = Icon()
    cells = ic.mask(lambda d: d.pieslice([1, 4, 14, 22], 180, 360, fill=1))
    rnd = random.Random(seed)
    ic.paint(cells, r, lambda x, y: 0 if y < 7 and x < 8 else (1 if y < 9 else 2))
    for _ in range(dots):
        x, y = rnd.randint(3, 12), rnd.randint(7, 12)
        if (x, y) in cells:
            ic.put(x, y, r[3] if rnd.random() < 0.6 else r[0])
    return ic


def rope():
    ic = Icon()
    ring = ic.mask(lambda d: d.ellipse([1, 2, 14, 14], fill=1))
    hole = ic.mask(lambda d: d.ellipse([5, 6, 10, 10], fill=1))
    cells = ring - hole
    ic.paint(cells, ROPE, lambda x, y: 0 if (x + y) % 3 == 0 else (2 if (x - y) % 3 == 0 else 1))
    for (x, y) in cells:
        if (x + 1, y + 1) not in cells:
            ic.put(x, y, ROPE[3])
    return ic


def glass():
    ic = Icon()
    pane = ic.mask(lambda d: d.rectangle([2, 2, 13, 13], fill=1))
    def tone(x, y):
        if x in (2, 13) or y in (2, 13):
            return 3
        return 0 if x - y in (-3, -2, 2) else 1
    ic.paint(pane, GLASS, tone)
    for (x, y) in pane:
        c = ic.px[y][x]
        if x not in (2, 13) and y not in (2, 13) and c != GLASS[0]:
            ic.px[y][x] = (c[0], c[1], c[2], 170)
    return ic


def brick():
    ic = Icon()
    for (x0, y0) in ((1, 8), (4, 3)):
        top = ic.mask(lambda d: d.polygon([(x0, y0 + 2), (x0 + 8, y0 + 2), (x0 + 11, y0), (x0 + 3, y0)], fill=1))
        front = ic.mask(lambda d: d.rectangle([x0, y0 + 3, x0 + 8, y0 + 6], fill=1))
        side = ic.mask(lambda d: d.polygon([(x0 + 9, y0 + 3), (x0 + 11, y0 + 1), (x0 + 11, y0 + 4), (x0 + 9, y0 + 6)], fill=1))
        ic.paint(top, BRICK, lambda x, y: 0)
        ic.paint(front, BRICK, lambda x, y: 2 if (x + y) % 4 else 1)
        ic.paint(side, BRICK, lambda x, y: 3)
    return ic


def pyrite():
    ic, cells = stone(11, STONE, cracks=False)
    for (x, y, s) in ((4, 6, 4), (9, 4, 3), (9, 9, 4)):
        for dy in range(s):
            for dx in range(s):
                k = 0 if dy == 0 else (3 if dx == s - 1 else (1 if dx == 0 else 2))
                ic.put(x + dx, y + dy, PYRITE[k])
    return ic


def column(ic, pts, r):
    """Столбик кристалла: левая половина светлее, правая в тени, светлый штрих посередине."""
    cells = ic.mask(lambda d: d.polygon(pts, fill=1))
    xs = [x for x, _ in cells]
    mid = (min(xs) + max(xs)) / 2 if xs else 0
    ic.paint(cells, r, lambda x, y: 0 if (x, y - 1) not in cells else (1 if x < mid else 2))
    return cells


def base(ic, r, box):
    cells = ic.mask(lambda d: d.polygon(box, fill=1))
    ic.paint(cells, r, faceted(cells, r))
    return cells


def gem_pyrite():
    ic = Icon()
    base(ic, STONE, [(2, 12), (4, 10), (12, 10), (14, 12), (12, 15), (4, 15)])
    column(ic, [(3, 5), (5, 4), (7, 10), (5, 12)], GEM_GOLD)
    column(ic, [(7, 2), (9, 1), (11, 2), (11, 12), (7, 12)], GEM_GOLD)
    for y in range(4, 10):
        ic.put(8, y, GEM_GOLD[0])
    return ic


def gem_ruby():
    ic = Icon()
    base(ic, MAROON, [(1, 12), (5, 11), (9, 12), (13, 10), (15, 12), (13, 15), (3, 15)])
    column(ic, [(2, 6), (5, 4), (8, 11), (5, 12)], RUBY)
    column(ic, [(7, 2), (10, 1), (12, 3), (11, 12), (8, 12)], RUBY)
    for y in range(4, 10):
        ic.put(9, y, RUBY[0])
    return ic


def gem_silver():
    ic = Icon()
    cells = ic.mask(lambda d: d.polygon([(2, 7), (4, 3), (9, 2), (13, 4), (14, 9), (12, 13), (6, 14), (2, 11)], fill=1))
    ic.paint(cells, SILVER, faceted(cells, SILVER))
    for (x, y) in [(5, 6), (5, 7), (6, 8), (7, 8), (8, 7), (10, 5), (11, 6), (11, 7), (8, 11), (9, 11), (10, 10)]:
        if (x, y) in cells:
            ic.put(x, y, LEAD[3])
    for (x, y) in [(9, 3), (10, 4), (11, 5), (12, 6)]:
        if (x, y) in cells:
            ic.put(x, y, (255, 255, 255))
    return ic


def gem_emerald():
    ic = Icon()
    base(ic, DARK_ROCK, [(3, 12), (6, 10), (11, 10), (13, 12), (11, 15), (5, 15)])
    cells = ic.mask(lambda d: d.polygon([(8, 1), (14, 7), (8, 13), (2, 7)], fill=1))
    ic.paint(cells, EMERALD, lambda x, y: 1 if x + y < 15 else (2 if x <= 8 or y < 7 else 3))
    for (x, y) in [(5, 7), (6, 8), (7, 9), (8, 10), (6, 6), (7, 5)]:
        ic.put(x, y, EMERALD[0])
    return ic


def gem_lapis():
    ic = Icon()
    base(ic, PALE_ROCK, [(1, 12), (6, 11), (10, 12), (15, 11), (14, 15), (2, 15)])
    column(ic, [(2, 4), (5, 3), (6, 12), (3, 12)], LAPIS_GEM)
    column(ic, [(7, 1), (9, 0), (10, 2), (9, 12), (7, 12)], LAPIS_PALE)
    column(ic, [(10, 6), (13, 5), (15, 8), (11, 12)], LAPIS_GEM)
    for y in range(5, 10):
        ic.put(4, y, LAPIS_GEM[0])
    return ic


def main():
    os.makedirs(OUT, exist_ok=True)
    icons = {
        "wood": wood(),
        "stone": stone(1)[0],
        "fiber": fiber(),
        "dirt": mound(DIRT, 3, 9),
        "sand": mound(SAND, 4, 12),
        "rope": rope(),
        "charcoal": coal(CHAR, 9),
        "glass": glass(),
        "brick": brick(),
        "coal": coal(),
        "ironore": ore(IRON_ORE, 21, [(5, 5), (9, 7), (6, 10), (11, 4)]),
        "goldore": ore(GOLD, 22, [(4, 7), (8, 4), (10, 9)]),
        "lapis": gem_lapis(),
        "silverore": gem_silver(),
        "leadore": ore(LEAD, 25, [(4, 6), (8, 5), (9, 10), (12, 7)]),
        "pyrite": gem_pyrite(),
        "ruby": gem_ruby(),
        "emerald": gem_emerald(),
        "ironingot": ingot(STEEL),
        "goldingot": ingot(GOLD),
    }
    for name, ic in icons.items():
        ic.outline()
        ic.save(name)
    print("иконок:", len(icons), "в", os.path.normpath(OUT))


if __name__ == "__main__":
    main()
