"""Осмотр на H по видео Hold My Items «loop punchy sword inspect» (docs/reference/hmi/inspect10_*.png,
кадры по 0,1 с). Один клип `inspect_hmi` для меча, топора и молота:

  0,0–0,4 с   рука поднимается снизу, инструмент ложится плашмя остриём влево, плоскостью к нам;
  0,4–1,55 с  держит и медленно поворачивает (блик);
  1,55–2,3 с  быстрый переворот: кисть уходит вправо, остриё ныряет вниз, по часовой через «влево»
              встаёт вертикально, ребром, и докручивается другой плоскостью к нам;
  2,3–3,55 с  держит вверх-вправо, чуть поворачивая;
  3,55–4,2 с  опускает (вертикально, ребром) и в покой.

Позы — в осях камеры: кулак — точка экрана (x, y от −1 до 1) и глубина, инструмент — поворот
плоской позы (`W_FLAT`) вокруг оси взгляда на `a`° (+ против часовой) и вокруг своей рукояти на `r`°.

python tools/hmi_inspect_gen.py  → перезаписывает assets/animations/inspect/{sword,axe,hammer}.ron
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from swing_gen import REST, add, cross, euler_of, mat_euler, mm, transpose  # noqa: E402


def norm(v):
    return math.sqrt(sum(x * x for x in v))

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TAN = math.tan(math.radians(65.0 / 2))
ASP = 16 / 9
SHOULDER = REST["ap"]


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def unit(v):
    n = norm(v)
    return tuple(x / n for x in v)


def rot(axis, deg):
    x, y, z = unit(axis)
    a = math.radians(deg)
    c, s, t = math.cos(a), math.sin(a), 1 - math.cos(a)
    return (
        (t * x * x + c, t * x * y - s * z, t * x * z + s * y),
        (t * x * y + s * z, t * y * y + c, t * y * z - s * x),
        (t * x * z - s * y, t * y * z + s * x, t * z * z + c),
    )


def basis(ydir, xhint):
    """Ось модели Y — по `ydir`, X (нормаль плоской стороны) — ближе к `xhint`."""
    y = unit(ydir)
    z = unit(cross(xhint, y))
    x = cross(y, z)
    return tuple(tuple((x, y, z)[j][i] for j in range(3)) for i in range(3))


# Все позы дальше от камеры в DEPTH раз: в видео меч меньше на экране.
DEPTH = 1.22


def screen(sx, sy, d):
    d *= DEPTH
    return (sx * TAN * ASP * d, sy * TAN * d, -d)


# Плашмя: остриё влево и чуть вниз, плоскость к камере и немного вверх (смотрим чуть сверху).
W_FLAT = basis((-0.95, -0.25, 0.12), (0.0, 0.45, 1.0))
CAM_Z = (0.0, 0.0, 1.0)
CAM_X = (1.0, 0.0, 0.0)


def W(a=0.0, r=0.0, lean=0.0):
    """Плоская поза, повёрнутая вокруг рукояти на `r`, вокруг оси взгляда на `a`, наклон от нас `lean`."""
    y_local = (0.0, 1.0, 0.0)
    return mm(rot(CAM_X, -lean), mm(rot(CAM_Z, a), mm(W_FLAT, rot(y_local, r))))


def fmt(v):
    return "(" + ", ".join(f"{x:.4g}" if abs(x) >= 1e-4 else "0.0" for x in v) + ")"


class Clip:
    def __init__(self):
        self.keys = []
        self.events = []

    def pose(self, s, fist, w, ease="InOut"):
        d = sub(fist, SHOULDER)
        length = norm(d)
        yaw = math.degrees(math.atan2(-d[0], -d[2]))
        pitch = math.degrees(math.asin(max(-1.0, min(1.0, d[1] / length))))
        a = mat_euler(yaw, pitch, 0.0)
        tool_rot = euler_of(mm(transpose(a), w))
        self.keys.append((s, f"arm: (pos: {fmt(SHOULDER)}, rot: {fmt((yaw, pitch, 0.0))}), tool: (pos: {fmt((0.0, 0.0, -length))}, rot: {fmt(tool_rot)}), ease: {ease}"))

    def rest(self, s, ease):
        self.keys.append((s, f"ease: {ease}"))


UP = dict(a=-126.0, r=180.0, lean=10.0)  # вверх-вправо, другой плоскостью к нам, остриё чуть от нас


def build():
    """Ключи по кадрам видео 20 к/с (docs/reference/hmi/inspect20_*.png, кадр = 0,05 с)."""
    c = Clip()
    P = c.pose
    c.events.append((0.02, 'Sound("grip_rustle")'))
    # Подъём снизу из середины: остриё вверх-влево (к0,2) → влево (к0,3) → плашмя вниз-влево (к0,35).
    P(0.12, screen(0.05, -0.90, 0.92), W(a=-60.0, r=10.0), ease="OutQuad")
    P(0.20, screen(0.08, -0.58, 0.90), W(a=-60.0, r=8.0), ease="Linear")
    P(0.25, screen(0.12, -0.52, 0.80), W(a=-36.0, r=5.0), ease="Linear")
    P(0.30, screen(0.15, -0.50, 0.72), W(a=-15.0, r=2.0), ease="Linear")
    P(0.35, screen(0.16, -0.50, 0.68), W(), ease="OutQuad")
    # Плашмя: остриё медленно приподнимается, кисть чуть вправо (к7–20).
    P(0.55, screen(0.165, -0.495, 0.68), W(a=-2.0, r=-2.0), ease="InOut")
    P(0.80, screen(0.17, -0.49, 0.68), W(a=-4.0, r=-4.0), ease="InOut")
    P(1.00, screen(0.175, -0.49, 0.68), W(a=-5.0, r=-3.0), ease="InOut")
    # Поворот на ребро: клинок темнеет, остриё опускается (к21–31).
    P(1.15, screen(0.175, -0.50, 0.68), W(a=-2.0, r=10.0), ease="InOut")
    P(1.30, screen(0.18, -0.51, 0.68), W(a=2.0, r=22.0), ease="InOut")
    P(1.45, screen(0.18, -0.52, 0.68), W(a=5.0, r=32.0), ease="InOut")
    P(1.55, screen(0.19, -0.52, 0.69), W(a=6.0, r=36.0), ease="InOut")
    # Оборот по часовой (к32–42): кисть уходит вправо и от нас, остриё вверх-влево и маленькое,
    # за краем экрана меч проходит «вверх → вправо → вниз», выходит остриём вниз-влево,
    # потом влево ребром, вверх-влево, почти вертикально и встаёт вверх-вправо плоскостью к нам.
    P(1.60, screen(0.32, -0.40, 0.84), W(a=-30.0, r=40.0), ease="InQuad")
    P(1.65, screen(0.55, -0.44, 0.92), W(a=-38.0, r=45.0), ease="Linear")
    P(1.70, screen(0.78, -0.58, 0.80), W(a=-120.0, r=55.0), ease="Linear")
    P(1.75, screen(0.80, -0.80, 0.70), W(a=-205.0, r=65.0), ease="Linear")
    P(1.80, screen(0.66, -0.88, 0.64), W(a=-285.0, r=75.0), ease="Linear")
    P(1.85, screen(0.52, -0.80, 0.62), W(a=-330.0, r=85.0), ease="Linear")
    P(1.90, screen(0.40, -0.68, 0.60), W(a=-375.0, r=90.0), ease="Linear")
    P(1.95, screen(0.28, -0.63, 0.60), W(a=-410.0, r=95.0, lean=4.0), ease="Linear")
    P(2.00, screen(0.14, -0.64, 0.60), W(a=-453.0, r=110.0, lean=8.0), ease="Linear")
    P(2.05, screen(0.00, -0.70, 0.60), W(a=-475.0, r=150.0, lean=10.0), ease="OutQuad")
    P(2.10, screen(-0.07, -0.73, 0.60), W(a=UP["a"] - 4.0, r=184.0, lean=UP["lean"]), ease="OutQuad")
    P(2.22, screen(-0.08, -0.72, 0.60), W(**UP), ease="Bezier(0.3, 0.0, 0.3, 1.0)")
    # Держит вверх-вправо почти неподвижно (к42–65).
    P(2.50, screen(-0.085, -0.715, 0.60), W(a=UP["a"] + 1.0, r=183.0, lean=UP["lean"]), ease="InOut")
    P(2.80, screen(-0.09, -0.71, 0.60), W(a=UP["a"] + 2.0, r=186.0, lean=UP["lean"]), ease="InOut")
    P(3.05, screen(-0.085, -0.715, 0.60), W(a=UP["a"] + 1.0, r=184.0, lean=UP["lean"]), ease="InOut")
    P(3.25, screen(-0.08, -0.72, 0.60), W(**UP), ease="InOut")
    # Опускает: вертикально, ребром, вниз и чуть вправо, маленький (к66–73).
    P(3.30, screen(-0.06, -0.74, 0.62), W(a=-106.0, r=150.0, lean=6.0), ease="InQuad")
    P(3.35, screen(-0.03, -0.80, 0.64), W(a=-100.0, r=100.0, lean=3.0), ease="Linear")
    P(3.45, screen(0.05, -0.92, 0.72), W(a=-100.0, r=92.0), ease="Linear")
    P(3.60, screen(0.14, -1.0, 0.82), W(a=-100.0, r=90.0), ease="OutQuad")
    P(3.80, screen(0.15, -1.0, 0.82), W(a=-100.0, r=90.0), ease="InOut")
    c.rest(4.15, "Bezier(0.4, 0.0, 0.2, 1.0)")
    c.events.append((1.62, 'Sound("whoosh")'))
    c.events.append((1.85, 'Sound("whoosh")'))
    c.events.append((2.10, 'Sound("metal_ring")'))
    return c


HEADER = """#![enable(implicit_some)]
// Осмотр на H: {title} — как в видео Hold My Items «loop punchy sword inspect».
// СГЕНЕРИРОВАНО: python tools/hmi_inspect_gen.py (правь скрипт, а не этот файл).
// Кадры видео: docs/reference/hmi/inspect10_*.png (по 0,1 с).
(
    variants: ["inspect_hmi"],
    camera_pitch: -3.0,
    afterimage: true,
    afterimage_speed: 700.0,
    cancel_blend: 0.15,
    glint_from: {glint},
    clips: {{
"""


def ron(c, title, glint):
    dur = c.keys[-1][0]
    out = [HEADER.format(title=title, glint=glint)]
    out.append('        "inspect_hmi": (')
    out.append(f"            duration: {dur:.3f},")
    out.append("            spline: true,")
    out.append("            keys: [")
    out.append("                (t: 0.0),")
    for s, body in c.keys:
        out.append(f"                (t: {s / dur:.4f}, {body}),")
    out.append("            ],")
    ev = ", ".join(f"({s / dur:.4f}, {e})" for s, e in sorted(c.events))
    out.append(f"            events: [{ev}],")
    out.append("            cancel: 1.0,")
    out.append(f"            look: ({0.3 / dur:.4f}, {3.6 / dur:.4f}),")
    out.append(f"            glint: ({0.4 / dur:.4f}, {1.5 / dur:.4f}),")
    out.append("        ),")
    out.append("    },")
    out.append(")")
    return "\n".join(out) + "\n"


def main():
    c = build()
    for tool, title, glint in [("sword", "меч", 0.28), ("axe", "топор", 0.72), ("hammer", "молот", 0.75)]:
        path = os.path.join(ROOT, "assets", "animations", "inspect", f"{tool}.ron")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(ron(c, title, glint))
        print(f"{tool}: {c.keys[-1][0]:.2f} с, ключей {len(c.keys)}")


if __name__ == "__main__":
    main()
