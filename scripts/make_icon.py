# Иконка Dreamore: тёплая оранжевая плитка, крупная белая «D» с тёмной обводкой,
# внутри буквы — морская вода с пузырями. Запуск: python scripts/make_icon.py
# Пишет assets/icon.png (1024) и assets/icon.ico (16..256).
import math
import os
from PIL import Image, ImageDraw, ImageFilter

S = 1024
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(len(a)))


def gradient(size, top, bottom, angle=0.0):
    img = Image.new("RGBA", (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = (y + x * angle) / (size * (1 + angle))
            px[x, y] = lerp(top, bottom, t) + (255,)
    return img


def d_shape(cx, cy, h, w, inset=0):
    """Контур буквы D: прямая спина слева и полуэллипс справа."""
    top, bot = cy - h / 2 + inset, cy + h / 2 - inset
    left = cx - w / 2 + inset
    straight = left + w * 0.28
    rx = cx + w / 2 - inset - straight
    ry = (bot - top) / 2
    pts = [(left, top), (straight, top)]
    for i in range(0, 61):
        a = -math.pi / 2 + math.pi * i / 60
        pts.append((straight + rx * math.cos(a), (top + bot) / 2 + ry * math.sin(a)))
    pts += [(straight, bot), (left, bot)]
    return pts


def main():
    # Плитка со скруглёнными углами и мягкой тенью.
    tile = gradient(S, (255, 176, 64), (226, 76, 28), 0.35)
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle((40, 40, S - 40, S - 40), radius=210, fill=255)
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle((52, 64, S - 32, S - 20), radius=210, fill=(80, 20, 0, 140))
    out.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(18)))
    out.paste(tile, (0, 0), mask)
    d = ImageDraw.Draw(out)
    # Блик на плитке.
    gloss = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(gloss).ellipse((-200, -520, S + 200, 420), fill=(255, 255, 255, 46))
    gm = Image.new("L", (S, S), 0)
    gm.paste(mask)
    out.alpha_composite(Image.composite(gloss, Image.new("RGBA", (S, S)), gm))
    # Тёмные концентрические волны за буквой.
    rings = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    for r, a in [(420, 60), (330, 46)]:
        ImageDraw.Draw(rings).ellipse((S / 2 - r, S / 2 - r, S / 2 + r, S / 2 + r), outline=(150, 40, 0, a), width=26)
    out.alpha_composite(rings)

    cx, cy, h, w = S / 2 + 10, S / 2 + 10, 620, 560
    # Обводка, белая буква, вода внутри.
    sh = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(sh).polygon(d_shape(cx + 14, cy + 22, h + 70, w + 70), fill=(90, 24, 4, 130))
    out.alpha_composite(sh.filter(ImageFilter.GaussianBlur(10)))
    d.polygon(d_shape(cx, cy, h + 70, w + 70), fill=(20, 33, 61, 255))
    d.polygon(d_shape(cx, cy, h, w), fill=(250, 252, 255, 255))
    hole = d_shape(cx + 40, cy, h, w, inset=150)
    water = gradient(S, (92, 232, 238), (18, 96, 170), 0.0)
    hm = Image.new("L", (S, S), 0)
    ImageDraw.Draw(hm).polygon(hole, fill=255)
    # Тёмная кромка вокруг воды.
    ImageDraw.Draw(out).polygon(d_shape(cx + 40, cy, h + 36, w + 36, inset=150), fill=(20, 33, 61, 255))
    out.paste(water, (0, 0), hm)
    # Пузыри в воде и над буквой.
    for bx, by, br in [(560, 600, 34), (610, 520, 22), (585, 440, 14), (640, 400, 10), (520, 470, 12)]:
        d.ellipse((bx - br, by - br, bx + br, by + br), outline=(235, 255, 255, 255), width=max(4, br // 4))
        d.ellipse((bx - br * 0.45, by - br * 0.55, bx - br * 0.05, by - br * 0.15), fill=(255, 255, 255, 230))
    # Волна-блик на поверхности воды в букве.
    d.arc((450, 330, 700, 420), 200, 340, fill=(220, 255, 255, 200), width=10)
    # Блик на спине буквы.
    d.rounded_rectangle((cx - w / 2 + 40, cy - h / 2 + 40, cx - w / 2 + 80, cy + h / 2 - 120), radius=20, fill=(255, 255, 255, 255))
    d.rounded_rectangle((cx - w / 2 + 34, cy - h / 2 + 34, cx - w / 2 + 64, cy - h / 2 + 260), radius=14, fill=(210, 236, 255, 255))

    os.makedirs(os.path.join(root, "assets"), exist_ok=True)
    png = os.path.join(root, "assets", "icon.png")
    out.save(png)
    out.save(os.path.join(root, "assets", "icon.ico"), sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
    # Сырые RGBA 64x64 для значка окна (вшиваются в exe через include_bytes!).
    with open(os.path.join(root, "assets", "icon64.rgba"), "wb") as f:
        f.write(out.resize((64, 64), Image.LANCZOS).tobytes())
    print("saved", png)


main()
