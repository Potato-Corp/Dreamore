# Заголовок меню пиксель-артом: буквы нарисованы по сетке (не шрифтом), «DREAM» тёплым оранжевым,
# «ORE» ледяным кристаллом. Ступенчатый градиент с дизерингом, блики и тени по граням, объёмный торец,
# двойная обводка, искорки, пиксельное отражение снизу. Рисуется маленьким, потом увеличивается
# в SCALE раз без сглаживания. Запуск: python scripts/make_title.py → assets/title.png
import math
import os
from PIL import Image, ImageDraw

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
H = 36          # высота букв в пикселях
S = 9           # толщина штриха
GAP = 3         # между буквами
SLANT = 0.14    # наклон вправо (сдвиг строки на пиксель высоты)
DEPTH = 5       # глубина торца вниз
SCALE = 6       # увеличение готовой картинки
PAD = 10

BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]

# Цвета от верха к низу (ступени градиента), торец, блик и тень на гранях.
WARM = {
    "ramp": [(255, 244, 168), (255, 214, 92), (255, 176, 52), (250, 136, 34), (230, 96, 26), (196, 64, 22)],
    "edge_hi": (255, 252, 222),
    "edge_lo": (150, 44, 18),
    "side": [(170, 58, 24), (138, 42, 22), (108, 30, 22)],
}
ICE = {
    "ramp": [(244, 255, 255), (198, 242, 255), (150, 220, 255), (104, 190, 248), (72, 152, 232), (52, 112, 206)],
    "edge_hi": (255, 255, 255),
    "edge_lo": (34, 78, 168),
    "side": [(40, 92, 180), (32, 70, 150), (26, 52, 118)],
}
OUTLINE = (24, 16, 44)
OUTLINE2 = (60, 40, 96)


# ---------- Буквы: маски ----------

def rrect(d, box, radius, fill, square=None):
    """Скруглённый прямоугольник; square — какая сторона остаётся с прямыми углами (left/bottom)."""
    x0, y0, x1, y1 = box
    r = max(0, min(radius, (x1 - x0) // 2, (y1 - y0) // 2))
    d.rounded_rectangle(box, radius=r, fill=fill)
    if square == "left":
        d.rectangle((x0, y0, x0 + r, y1), fill=fill)
    elif square == "bottom":
        d.rectangle((x0, y1 - r, x1, y1), fill=fill)


def canvas(w):
    img = Image.new("1", (w, H), 0)
    return img, ImageDraw.Draw(img)


def letter_D():
    w = 30
    img, d = canvas(w)
    rrect(d, (0, 0, w - 1, H - 1), 15, 1, "left")
    rrect(d, (S, S, w - 1 - S, H - 1 - S), 7, 0, "left")
    return img


def letter_R():
    w = 30
    img, d = canvas(w)
    bowl = 21
    rrect(d, (0, 0, w - 1, bowl), 10, 1, "left")
    rrect(d, (S, S - 2, w - 1 - S, bowl - S + 2), 3, 0, "left")
    d.rectangle((0, 0, S - 1, H - 1), fill=1)
    # Нога по диагонали.
    d.polygon([(11, bowl - 4), (20, bowl - 4), (w - 1, H - 1), (w - 1 - S - 2, H - 1)], fill=1)
    return img


def letter_E():
    w = 25
    img, d = canvas(w)
    d.rectangle((0, 0, S - 1, H - 1), fill=1)
    d.rectangle((0, 0, w - 1, S - 2), fill=1)
    d.rectangle((0, H // 2 - 4, w - 4, H // 2 + 3), fill=1)
    d.rectangle((0, H - S + 1, w - 1, H - 1), fill=1)
    return img


def letter_A():
    w = 32
    img, d = canvas(w)
    rrect(d, (0, 0, w - 1, H - 1), 14, 1, "bottom")
    rrect(d, (S, S - 1, w - 1 - S, H // 2 + 1), 5, 0, "bottom")
    d.rectangle((S, H // 2 + 9, w - 1 - S, H - 1), fill=0)
    return img


def letter_M():
    w = 40
    img, d = canvas(w)
    d.rectangle((0, 0, S - 1, H - 1), fill=1)
    d.rectangle((w - S, 0, w - 1, H - 1), fill=1)
    mid = w // 2
    d.polygon([(0, 0), (S + 1, 0), (mid, 18), (w - S - 2, 0), (w - 1, 0), (w - 1, 6),
               (mid + 1, 27), (mid - 1, 27), (0, 6)], fill=1)
    return img


def letter_O():
    w = 32
    img, d = canvas(w)
    rrect(d, (0, 0, w - 1, H - 1), 14, 1)
    rrect(d, (S, S, w - 1 - S, H - 1 - S), 5, 0)
    return img


LETTERS = {"D": letter_D, "R": letter_R, "E": letter_E, "A": letter_A, "M": letter_M, "O": letter_O}


def mix(a, b, k):
    return tuple(round(a[i] + (b[i] - a[i]) * k) for i in range(3))


def bounce(i):
    """Буквы чуть «подпрыгивают» волной."""
    return round(math.sin(i * 0.9) * 1.6)


# ---------- Сборка ----------

def build():
    word = [(c, WARM) for c in "DREAM"] + [(c, ICE) for c in "ORE"]
    masks = [(LETTERS[c](), pal) for c, pal in word]
    total = sum(m.width for m, _ in masks) + GAP * (len(masks) - 1) + 4  # лишний зазор между DREAM и ORE
    W = total + int(H * SLANT) + DEPTH + PAD * 2 + 4
    HH = H + DEPTH + PAD * 2 + 4
    top0 = PAD + 2
    owner = [[-1] * W for _ in range(HH)]
    x = PAD
    for i, (m, _) in enumerate(masks):
        if i == 5:
            x += 4
        px = m.load()
        for yy in range(H):
            sx = round((H - 1 - yy) * SLANT)
            for xx in range(m.width):
                if px[xx, yy]:
                    owner[top0 + bounce(i) + yy][x + sx + xx] = i
        x += m.width + GAP

    def inside(xx, yy):
        return 0 <= xx < W and 0 <= yy < HH and owner[yy][xx] >= 0

    img = Image.new("RGBA", (W, HH), (0, 0, 0, 0))
    out = img.load()

    # Торец: буква, сдвинутая вниз-вправо, там, где самой буквы нет. Дальше от лица — темнее.
    side = {}
    for k in range(DEPTH, 0, -1):
        for yy in range(HH):
            for xx in range(W):
                sx, sy = xx - (k + 1) // 2, yy - k
                if inside(sx, sy) and not inside(xx, yy):
                    side[(xx, yy)] = (owner[sy][sx], k)
    for (xx, yy), (i, k) in side.items():
        sides = masks[i][1]["side"]
        out[xx, yy] = sides[min(len(sides) - 1, (k - 1) * len(sides) // DEPTH)] + (255,)

    # Лицевая сторона букв.
    for yy in range(HH):
        for xx in range(W):
            i = owner[yy][xx]
            if i < 0:
                continue
            pal = masks[i][1]
            ramp = pal["ramp"]
            row = yy - (top0 + bounce(i))
            # Ступени градиента, на стыке ступеней — дизеринг по матрице Байера.
            f = row / (H - 1) * (len(ramp) - 1)
            base = int(f)
            frac = f - base
            step = base + (1 if frac * 16 > BAYER[yy % 4][xx % 4] + 8 else 0) if frac > 0.5 else base
            col = ramp[min(step, len(ramp) - 1)]
            up, left = inside(xx, yy - 1), inside(xx - 1, yy)
            down, right = inside(xx, yy + 1), inside(xx + 1, yy)
            if not up or not left:
                col = pal["edge_hi"] if not up else mix(col, pal["edge_hi"], 0.55)
            elif not down or not right:
                col = pal["edge_lo"] if not down else mix(col, pal["edge_lo"], 0.6)
            elif not inside(xx, yy - 2) or not inside(xx - 2, yy):
                col = mix(col, pal["edge_hi"], 0.3)
            # Глянцевая полоса в верхней трети.
            if 7 <= row <= 8 and up and down:
                col = mix(col, (255, 255, 255), 0.45)
            # Кристаллические грани у ORE: светлая и тёмная диагонали.
            if pal is ICE and up and down and left and right:
                diag = (xx + yy * 2) % 17
                if diag == 0:
                    col = mix(col, (255, 255, 255), 0.6)
                elif diag == 1:
                    col = mix(col, pal["edge_lo"], 0.35)
            out[xx, yy] = col + (255,)

    # Двойная обводка: тёмная вплотную, фиолетовая снаружи.
    filled = [[out[xx, yy][3] > 0 for xx in range(W)] for yy in range(HH)]
    for xx, yy in ring(filled, W, HH):
        out[xx, yy] = OUTLINE + (255,)
        filled[yy][xx] = True
    for xx, yy in ring(filled, W, HH, diag=False):
        out[xx, yy] = OUTLINE2 + (255,)

    # Искорки: четырёхлучевые звёздочки на буквах и рядом.
    for sx, sy, big in [(PAD + 7, PAD + 4, True), (PAD + 118, PAD + 3, False), (W - PAD - 34, PAD + 5, True),
                        (W - PAD - 72, PAD + 28, False), (PAD + 66, PAD + 31, False)]:
        star(out, sx, sy, big, W, HH)
    return img


def ring(filled, W, HH, diag=True):
    nb = [(-1, 0), (1, 0), (0, -1), (0, 1)] + ([(-1, -1), (1, -1), (-1, 1), (1, 1)] if diag else [])
    res = []
    for yy in range(HH):
        for xx in range(W):
            if not filled[yy][xx] and any(
                0 <= xx + dx < W and 0 <= yy + dy < HH and filled[yy + dy][xx + dx] for dx, dy in nb
            ):
                res.append((xx, yy))
    return res


def star(out, x, y, big, W, HH):
    pts = {(0, 0): 255}
    arm = 3 if big else 2
    for k in range(1, arm + 1):
        a = 255 if k < arm else 170
        for dx, dy in [(k, 0), (-k, 0), (0, k), (0, -k)]:
            pts[(dx, dy)] = a
    for (dx, dy), a in pts.items():
        if 0 <= x + dx < W and 0 <= y + dy < HH:
            base = out[x + dx, y + dy]
            if base[3] == 0:
                out[x + dx, y + dy] = (255, 255, 255, a)
            else:
                out[x + dx, y + dy] = mix(base[:3], (255, 255, 255), a / 255) + (255,)


def reflection(img):
    """Пиксельное отражение: перевёрнуто, сжато вдвое, строки сдвинуты волной, тает книзу."""
    bbox = img.getbbox()
    src = img.crop((0, 0, img.width, bbox[3])).transpose(Image.FLIP_TOP_BOTTOM)
    rh = src.height // 2
    out = Image.new("RGBA", (img.width, rh), (0, 0, 0, 0))
    for y in range(rh):
        row = src.crop((0, y * 2, img.width, y * 2 + 1))
        shift = round(math.sin(y * 0.8) * 1.5)
        fade = int(110 * (1 - y / rh))
        r, g, b, a = row.split()
        a = a.point(lambda v: v * fade // 255)
        out.paste(Image.merge("RGBA", (r, g, b, a)), (shift, y))
    return out


def main():
    img = build()
    refl = reflection(img)
    full = Image.new("RGBA", (img.width, img.getbbox()[3] + 1 + refl.height), (0, 0, 0, 0))
    full.alpha_composite(img.crop((0, 0, img.width, img.getbbox()[3])), (0, 0))
    full.alpha_composite(refl, (0, img.getbbox()[3] + 1))
    big = full.resize((full.width * SCALE, full.height * SCALE), Image.NEAREST)
    path = os.path.join(root, "assets", "title.png")
    big.save(path)
    print(path, big.size, "native", full.size)


if __name__ == "__main__":
    main()
