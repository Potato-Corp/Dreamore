"""Первичная генерация исходников иконок assets/icons_src/*.pxl (один раз; дальше .pxl правятся руками).

  python tools/icon_sources.py          # создать только отсутствующие файлы
  python tools/icon_sources.py --force  # перезаписать всё (ручные правки пропадут!)

Формат .pxl: строки сетки, один символ = пиксель (палитра palette.txt, '.' — пусто).
Строки с '@' — директивы:
  @size 16|24           размер холста (иначе по сетке)
  @template <имя>       взять сетку шаблона _templates/<имя>.pxl
  @ramp 1=M 2=P ...     слоты-цифры шаблона -> символы палитры
  @color 1=#rrggbb ...  слоты-цифры -> произвольный цвет (рыбы: цвета вида из species.rs)
  @swap g=K S=k ...     заменить символы палитры (перекраска шаблона)
  @highlight            проход блика сверху-слева
"""

import os
import re
import sys

ROOT = os.path.join(os.path.dirname(__file__), "..")
SRC = os.path.join(ROOT, "assets", "icons_src")
TPL = os.path.join(SRC, "_templates")
FORCE = "--force" in sys.argv


def put(path, text):
    if os.path.exists(path) and not FORCE:
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text.strip("\n") + "\n")
    print("wrote", os.path.relpath(path, ROOT))


def grid(rows, w):
    for r in rows:
        assert len(r) == w, (len(r), r)
    return "\n".join(rows)


# ---------------- Шаблоны (слоты: 1 блик, 2 свет, 3 основа, 4 тень) ----------------

TEMPLATES = {
    # Друза: три призмы на каменном бугре.
    "gem": [
        "................",
        ".......1........",
        "......123.......",
        "......234..1....",
        "......134.123...",
        "..1...134.234...",
        ".123..234.234...",
        ".234..234.234...",
        ".234..234.234...",
        ".234..234.234...",
        ".234..234.234...",
        ".234..234.234...",
        "..SgGGGGGGGgS...",
        ".SggGgggggggggS.",
        ".sSSgggggggSSSs.",
        "................",
    ],
    # Кусок руды: камень с вкраплениями (слоты — вкрапления).
    "ore": [
        "................",
        "................",
        ".....GGGG.......",
        "...GGgggggG.....",
        "..Ggggg12gggS...",
        "..Gg12g34ggggS..",
        ".Gggg34ggg12gS..",
        ".Gggggggg234gSS.",
        ".Gg12gggggggggS.",
        ".gg234ggg12gSSS.",
        ".Sgg4gggg34gSSs.",
        "..SggggggggSSs..",
        "..SSSgggSSSSs...",
        "....sSSSSSss....",
        "................",
        "................",
    ],
    # Слиток: верх светлый, перед основной, правый бок в тени.
    "ingot": [
        "................",
        "................",
        "................",
        "................",
        "................",
        "....11111111....",
        "...1222222223...",
        "..121222222234..",
        ".12222222223444.",
        ".33333333334444.",
        ".3333333333444..",
        ".333333333344...",
        ".44444444444....",
        "................",
        "................",
        "................",
    ],
    # Рыбы (нос вправо): 1 блик спины, 2 спина, 3 тень, 5 брюхо, 6 плавники, 8 полоса/спина.
    "fish_slim": [
        "................",
        "................",
        "................",
        "................",
        ".......666......",
        "66...11222222...",
        "666.1228222222..",
        ".66122282222kM2.",
        "..6122282222222.",
        ".66355585555553.",
        "666.355555553...",
        "66...3355533....",
        ".......66.......",
        "................",
        "................",
        "................",
    ],
    "fish_tall": [
        "................",
        "................",
        ".......66.......",
        "......6666......",
        ".....112222.....",
        "6...11222222....",
        "66.1122822222...",
        "6661222822kM2...",
        ".6612228222222..",
        "6663555855555...",
        "66.3355855553...",
        "6...33555553....",
        ".....335533.....",
        "......6666......",
        "................",
        "................",
    ],
    "fish_round": [
        "................",
        "................",
        "......6.6.......",
        "....6.1122.6....",
        ".....112222.....",
        "...6122222226...",
        "6..1222222222...",
        "66.12222222kM6..",
        "6661222222222...",
        "66.3555555553...",
        "6..3555555553.6.",
        "...6355555536...",
        ".....335533.....",
        "....6.6..6.6....",
        "................",
        "................",
    ],
    "fish_sword": [
        "................",
        "................",
        "................",
        ".....66.........",
        "......666.......",
        "6...11222222....",
        "66.1228222kM....",
        ".661222822222333",
        "66.355585553....",
        "6...3355533.....",
        "......66........",
        "................",
        "................",
        "................",
        "................",
        "................",
    ],
    "fish_flat": [
        "................",
        "................",
        "......66........",
        ".....1126.......",
        "....12222.......",
        "6..1222822......",
        "66122228222kM...",
        "6612222822222...",
        "66355558555553..",
        "6..355585553....",
        "....3555553.....",
        ".....33553......",
        "......66........",
        "................",
        "................",
        "................",
    ],
    "fish_eel": [
        "................",
        "................",
        "................",
        "................",
        "................",
        "........66......",
        "6....11222222...",
        "66.1222822222kM.",
        "6..3555855555553",
        ".....3333333....",
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
    ],
}

# ---------------- Уникальные 16x16 ----------------

UNIQUE16 = {
    "wood": [
        "................",
        "................",
        "................",
        "..oOOo..........",
        ".oOyyOoWWWWWWW..",
        "oOyooyOoooWoooW.",
        "oOyoWoyOWWoWWWWw",
        "oOyoWoyOWoWWWoWw",
        "oOyooyOooWWWoWWw",
        ".oOyyOoWoWWWoWww",
        "..oOOoWWWWoWWww.",
        "...ooowwwwwwww..",
        "................",
        "................",
        "................",
        "................",
    ],
    "stone": [
        "................",
        "................",
        "................",
        "......GGGG......",
        "....GGggggGS....",
        "...GggggggggS...",
        "..GgggGgggggSS..",
        "..GggGggggsgggS.",
        ".GgggggggsggggS.",
        ".Ggggggggsgggss.",
        ".SggggggsgggSSs.",
        "..SgggggggSSSs..",
        "...SSSggSSSss...",
        ".....sssss......",
        "................",
        "................",
    ],
    "dirt": [
        "................",
        "................",
        "................",
        "................",
        "......jjj.......",
        "....jjBBBj......",
        "...jBBBBBBBj....",
        "..jBBgBBBBBBb...",
        ".jBBBBBBBjBBBb..",
        ".jBBBBBBBBBBBbb.",
        ".BBBjBBBBgBBbbb.",
        "..bBBBBBBBBbbb..",
        "...bbbBBBbbbb...",
        ".....bbbbb......",
        "................",
        "................",
    ],
    "sand": [
        "................",
        "................",
        "................",
        "................",
        "................",
        "................",
        ".......ZZ.......",
        ".....ZZZJZ......",
        "....ZZJZZJJ.....",
        "...ZZZJZJJJJ....",
        "..ZZJZZJJJJaJ...",
        ".ZZZZJJJJJaJJa..",
        ".JJJJJJJaJJJaaa.",
        "..aaaaaaaaaaaa..",
        "................",
        "................",
    ],
    "fiber": [
        "................",
        ".........h..h...",
        "......h..hF.F...",
        ".......hFhFF....",
        "....h..FhFF.h...",
        ".....hFhFFFF....",
        "......FhFFf.....",
        "......AxAAa.....",
        ".....FhFFf......",
        "....FhFFf.......",
        "...FhFFf........",
        "..FhFff.........",
        ".FhFf...........",
        ".Fff............",
        "................",
        "................",
    ],
    "rope": [
        "................",
        "................",
        "................",
        ".....aAAAAa.....",
        "...aAxAAxAAAa...",
        "..aAxa....aAAa..",
        "..Axa......aAa..",
        ".aAa........Aa..",
        ".aAa........aAa.",
        ".aAa.......aAa..",
        "..aAa.....aAa...",
        "..aaAa..aAAaa...",
        "...aaAAAAAaaAx..",
        ".....aaaaa..Aa..",
        "............aA..",
        "................",
    ],
    "glass": [
        "................",
        "................",
        "..YYYYYYYYYYYY..",
        "..YCMCCCCCCCCY..",
        "..YMCCCCCCMCCY..",
        "..YCCCCCCMCCCY..",
        "..YCCCCCMCCCCY..",
        "..YCCCCMCCCCCY..",
        "..YCCCMCCCCCCY..",
        "..YCCMCCCCCCcY..",
        "..YCCCCCCCCccY..",
        "..YCCCCCCCcccY..",
        "..YcccccccccYY..",
        "..YYYYYYYYYYYY..",
        "................",
        "................",
    ],
    "brick": [
        "................",
        "................",
        "................",
        "..GGGGGsGGGGGG..",
        "..GggggsGggggS..",
        "..gSSSSsgSSSSS..",
        "..ssssssssssss..",
        "..GGsGGGGGsGGG..",
        "..GgsGggggsGgS..",
        "..gSsgSSSSsgSS..",
        "..ssssssssssss..",
        "..GGGGGsGGGGGG..",
        "..GggggsGggggS..",
        "..gSSSSsgSSSSS..",
        "................",
        "................",
    ],
    "charcoal": [
        "................",
        "................",
        "................",
        "................",
        "................",
        "......qQq.......",
        "....qQKKKq......",
        "...qKKKKKKk.qq..",
        "..qKKqKKKKkqQKq.",
        "..KKKKKKKkkKKKKk",
        ".qQqKKKKkkKKKKk.",
        ".QKKKqKkkkKKkk..",
        ".KKKKKKkk.kkk...",
        "..kkkkkk........",
        "................",
        "................",
    ],
    "bread": [
        "................",
        "................",
        "................",
        "................",
        "................",
        ".....AAAAA......",
        "...AxxAAxAAa....",
        "..AxxAAxAAAaa...",
        ".AxAAxAAxAAAaW..",
        ".AAAAAAAAAAaaW..",
        ".aAAAAAAAAaaWW..",
        "..aaaaaaaaaWWw..",
        "...WWWWWWWWww...",
        "................",
        "................",
        "................",
    ],
    "wheat": [
        "................",
        "...........xA...",
        "......xA..xAAa..",
        ".....xAAa.AAa...",
        "..xA.AAa.xAa....",
        ".xAAaAa.aAa.....",
        ".AAa.aAaAa......",
        "..Aa..aAa.......",
        "...a.aAa........",
        ".....Aa.........",
        "....AxA.........",
        "...aAa..........",
        "..aAa...........",
        ".aAa............",
        ".aa.............",
        "................",
    ],
}


# ---------------- Уникальные 24x24 (собираются кусками) ----------------

def canvas(n):
    return [["."] * n for _ in range(n)]


def rect(c, x0, y0, x1, y1, ch):
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            c[y][x] = ch


def rows(c):
    return ["".join(r) for r in c]


def workbench():
    c = canvas(24)
    # Столешница: светлая кромка сверху, волнистые полосы дерева, тёмный низ.
    rect(c, 2, 8, 21, 8, "y")
    rect(c, 2, 9, 21, 11, "o")
    for x in range(2, 22):
        c[9][x] = "O" if x < 21 else "W"
        # Волна волокон: две полосы, сдвиг по синусу.
        y = 10 + ((x // 3) % 2)
        c[y][x] = "W"
    rect(c, 2, 12, 21, 12, "W")
    c[12][21] = "w"
    # Ножки и перекладина.
    for x0 in (3, 19):
        rect(c, x0, 13, x0, 21, "o")
        rect(c, x0 + 1, 13, x0 + 1, 21, "W")
        c[21][x0] = "w"
        c[21][x0 + 1] = "w"
    rect(c, 5, 17, 18, 17, "O")
    rect(c, 5, 18, 18, 18, "W")
    # Молоток на столе: стальная голова и рукоять.
    rect(c, 5, 5, 8, 6, "I")
    c[5][5] = "m"
    c[5][6] = "m"
    rect(c, 5, 7, 8, 7, "i")
    rect(c, 9, 6, 15, 6, "O")
    rect(c, 9, 7, 15, 7, "W")
    # Гвозди.
    c[7][18] = "m"
    c[7][19] = "I"
    return rows(c)


def furnace():
    c = canvas(24)
    rect(c, 3, 4, 20, 21, "g")
    # Кромка света сверху-слева, тень справа-снизу.
    rect(c, 3, 4, 20, 4, "G")
    rect(c, 3, 4, 3, 21, "G")
    rect(c, 20, 5, 20, 21, "S")
    rect(c, 4, 21, 20, 21, "S")
    # Швы кладки.
    for y in (8, 12, 16):
        rect(c, 4, y, 19, y, "S")
    for y0, off in ((5, 0), (9, 4), (13, 0), (17, 4)):
        for x in range(6 + off, 20, 8):
            for y in range(y0, y0 + 3):
                if y < 21:
                    c[y][x] = "S"
    # Топка: тёмный проём, внутри угли и огонь.
    rect(c, 7, 11, 16, 19, "k")
    rect(c, 7, 11, 16, 11, "s")
    rect(c, 8, 17, 15, 18, "X")
    for x, y, ch in ((9, 16, "N"), (10, 15, "N"), (10, 16, "H"), (11, 14, "N"), (11, 15, "H"), (11, 16, "n"),
                     (12, 15, "N"), (12, 16, "H"), (13, 16, "N"), (14, 16, "N"), (13, 15, "N"), (12, 14, "N"),
                     (9, 18, "N"), (11, 18, "H"), (13, 18, "N")):
        c[y][x] = ch
    # Труба сверху.
    rect(c, 14, 1, 17, 3, "S")
    rect(c, 14, 1, 17, 1, "g")
    rect(c, 15, 1, 16, 1, "s")
    return rows(c)


def chest():
    c = canvas(24)
    # Крышка (выпуклая).
    rect(c, 4, 5, 19, 5, "O")
    rect(c, 3, 6, 20, 10, "o")
    rect(c, 3, 6, 20, 6, "y")
    for x in range(3, 21):
        c[8][x] = "W" if (x // 4) % 2 == 0 else "o"
    rect(c, 3, 10, 20, 10, "W")
    # Корпус.
    rect(c, 3, 11, 20, 20, "o")
    for y in (14, 17):
        for x in range(3, 21):
            c[y][x] = "W"
    rect(c, 3, 20, 20, 20, "w")
    rect(c, 20, 6, 20, 20, "W")
    # Кованые полосы.
    for x0 in (5, 17):
        rect(c, x0, 5, x0 + 1, 20, "I")
        rect(c, x0, 5, x0, 20, "m")
    # Замок посередине (золото).
    rect(c, 10, 9, 13, 13, "U")
    rect(c, 10, 9, 13, 9, "n")
    rect(c, 13, 10, 13, 13, "u")
    c[11][11] = "k"
    c[12][11] = "k"
    return rows(c)


def support():
    c = canvas(24)
    # Балка сверху.
    rect(c, 2, 4, 21, 7, "o")
    rect(c, 2, 4, 21, 4, "O")
    rect(c, 2, 7, 21, 7, "W")
    for x in range(3, 21, 4):
        c[5 + (x // 4) % 2][x] = "W"
    # Два столба.
    for x0 in (4, 16):
        rect(c, x0, 8, x0 + 3, 21, "o")
        rect(c, x0, 8, x0, 21, "O")
        rect(c, x0 + 3, 8, x0 + 3, 21, "W")
        for y in range(10, 21, 4):
            c[y][x0 + 1 + (y // 4) % 2] = "W"
        rect(c, x0, 21, x0 + 3, 21, "w")
    # Скобы.
    for x in (5, 17):
        c[8][x] = "I"
        c[8][x + 1] = "m"
    return rows(c)


def rod():
    c = canvas(24)
    # Удилище по диагонали: рукоять (пробка) внизу слева, кончик вверху справа.
    for i in range(19):
        x, y = 2 + i, 21 - i
        if i < 6:
            c[y][x] = "O" if i % 2 else "o"
            c[y][x + 1 if x < 23 else x] = "W"
        else:
            c[y][x] = "o" if i < 14 else "O"
    # Катушка.
    rect(c, 5, 15, 7, 17, "I")
    c[15][5] = "m"
    c[17][7] = "i"
    c[16][8] = "R"
    # Кольца-пропускники.
    for i in (9, 13, 17):
        c[21 - i - 1][2 + i] = "U"
    # Леска с кончика вниз и поплавок.
    tip = (20, 3)
    for y in range(4, 15):
        c[y][21] = "m" if y % 3 else "M"
    rect(c, 20, 15, 22, 16, "R")
    rect(c, 20, 17, 22, 17, "M")
    rect(c, 20, 18, 22, 18, "R")
    c[15][20] = "e"
    _ = tip
    return rows(c)


def basket():
    c = canvas(24)
    # Ручка дугой.
    for x in range(6, 18):
        dx = (x - 11.5) / 6.0
        y = int(round(9 - (1 - dx * dx) * 6))
        c[y][x] = "o"
        c[y + 1][x] = "W"
    # Корпус плетёный: чередование светлых и тёмных прутьев.
    rect(c, 3, 10, 20, 20, "o")
    for y in range(10, 21):
        for x in range(3, 21):
            c[y][x] = "O" if (x + (y // 2)) % 3 == 0 else ("o" if (x + y) % 2 else "W")
    rect(c, 3, 10, 20, 10, "y")
    rect(c, 3, 11, 20, 11, "O")
    rect(c, 4, 21, 19, 21, "w")
    rect(c, 20, 11, 20, 20, "W")
    # Рыбий хвост торчит.
    c[8][14] = "c"
    c[7][15] = "c"
    c[9][15] = "L"
    c[8][15] = "C"
    return rows(c)


UNIQUE24 = {
    "workbench": workbench,
    "furnace": furnace,
    "chest": chest,
    "support": support,
    "rod": rod,
    "basket": basket,
}

# Варианты шаблонов (палитра).
VARIANTS = {
    "ruby": "@template gem\n@ramp 1=M 2=e 3=R 4=r",
    "emerald": "@template gem\n@ramp 1=M 2=E 3=V 4=v",
    "tanzanite": "@template gem\n@ramp 1=M 2=z 3=T 4=t",
    "lapis": "@template gem\n@ramp 1=C 2=c 3=L 4=l\n@swap S=g s=S g=G",
    "pyrite": "@template gem\n@ramp 1=M 2=P 3=p 4=u",
    "ironore": "@template ore\n@ramp 1=e 2=p 3=X 4=u",
    "goldore": "@template ore\n@ramp 1=M 2=n 3=U 4=u",
    "silverore": "@template ore\n@ramp 1=M 2=m 3=I 4=i\n@swap G=g g=S S=s",
    "leadore": "@template ore\n@ramp 1=G 2=D 3=d 4=i",
    "coal": "@template ore\n@ramp 1=M 2=Q 3=q 4=K\n@swap G=q g=K S=k s=k",
    "ironingot": "@template ingot\n@ramp 1=M 2=m 3=I 4=i",
    "goldingot": "@template ingot\n@ramp 1=M 2=n 3=U 4=u",
    "cookedfish": "@template fish_slim\n@ramp 1=x 2=A 3=a 5=A 6=W 8=w\n@swap M=x",
}


def fish_variants():
    """Рыбы: шаблон по телу, цвета вида из species.rs (те же, что у 3D-рыб)."""
    text = open(os.path.join(ROOT, "src", "fishing", "species.rs"), encoding="utf-8").read()
    pat = re.compile(
        r'Species::\w+ => i\(\s*"[^"]+", "(\w+)", R::\w+, \([^)]*\), P::\w+, B::(\w+),\s*'
        r"\[\[([^\]]+)\], \[([^\]]+)\], \[([^\]]+)\], \[([^\]]+)\]\],\s*(true|false)"
    )
    out = {}

    def vivid(c):
        gray = sum(c) / 3
        return [min(1.0, max(0.0, (gray + (v - gray) * 1.35) * 1.08)) for v in c]

    def hexc(c):
        return "#" + "".join(f"{int(round(min(1, max(0, v)) * 255)):02x}" for v in c)

    def mix(a, b, t):
        return [x + (y - x) * t for x, y in zip(a, b)]

    for m in pat.finditer(text):
        fid, body = m.group(1), m.group(2).lower()
        back, belly, fin, mark = (vivid([float(v) for v in m.group(i).split(",")]) for i in range(3, 7))
        stripes = m.group(7) == "true"
        hi = mix(back, [1, 1, 1], 0.45)
        dark = mix(back, [0.05, 0.05, 0.12], 0.45)
        cols = {1: hi, 2: back, 3: dark, 5: belly, 6: fin, 8: mark if stripes else back}
        spec = " ".join(f"{k}={hexc(v)}" for k, v in cols.items())
        out[fid] = f"@template fish_{body}\n@color {spec}"
    return out


def main():
    for name, g in TEMPLATES.items():
        put(os.path.join(TPL, f"{name}.pxl"), "@size 16\n" + grid(g, 16))
    for name, g in UNIQUE16.items():
        put(os.path.join(SRC, f"{name}.pxl"), "@size 16\n@highlight\n" + grid(g, 16))
    for name, fn in UNIQUE24.items():
        put(os.path.join(SRC, f"{name}.pxl"), "@size 24\n@highlight\n" + grid(fn(), 24))
    for name, spec in {**VARIANTS, **fish_variants()}.items():
        put(os.path.join(SRC, f"{name}.pxl"), spec)


if __name__ == "__main__":
    main()
