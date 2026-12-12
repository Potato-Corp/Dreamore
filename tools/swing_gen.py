"""Генератор клипов ударов (задание docs/archive/SWING_REDO2.md, «удары заново №3»).

Позы — прямо углами плеча (ArmPivot) и кисти (ToolPivot), как в задании: (yaw, pitch, roll),
yaw + влево, pitch + вверх, roll + верх влево (clip.rs). Каждый клип — несколько «движений»:
у движения опорные позы по ходу p = 0..1 (через них гладкая кривая) и профиль скорости p(u)
по времени. Из этого берутся 8–20 ключей, игра проводит через них сплайн (clip.rs, spline: true).

python tools/swing_gen.py           → перезаписывает assets/animations/{axe,sword,pickaxe,scythe,hammer}.ron
python tools/swing_gen.py --print   → ещё и путь головы на экране по ключам
"""

import math
import os
import sys

FOV = 65.0
TAN = math.tan(math.radians(FOV / 2))
ASP = 16 / 9
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Голова инструмента в осях ToolPivot (hands::tool_head, печатает dump_sims).
HEAD = {"axe": (0, 0.538, -0.055), "sword": (0, 0.551, 0), "pickaxe": (0, 0.5, 0), "scythe": (0, 0.48, -0.132), "hammer": (0, 0.536, 0)}

REST = {"ap": (0.30, -0.35, 0.05), "ar": (-8.0, 0.0, 0.0), "tp": (0.0, 0.0, -0.72), "tr": (18.0, -15.0, 0.0)}
CH = ("ap", "ar", "tp", "tr")
KEY_HZ = 120  # ключей в секунду


# --- поза: словарь каналов, каждый — тройка -------------------------------------------------
def pose(**kw):
    p = dict(REST)
    p.update(kw)
    return p


def lerp3(a, b, k):
    return tuple(x + (y - x) * k for x, y in zip(a, b))


def mat_euler(yaw, pitch, roll):
    cy, sy = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    cp, sp = math.cos(math.radians(pitch)), math.sin(math.radians(pitch))
    cr, sr = math.cos(math.radians(roll)), math.sin(math.radians(roll))
    ry = ((cy, 0, sy), (0, 1, 0), (-sy, 0, cy))
    rx = ((1, 0, 0), (0, cp, -sp), (0, sp, cp))
    rz = ((cr, -sr, 0), (sr, cr, 0), (0, 0, 1))
    return mm(mm(ry, rx), rz)


def mm(a, b):
    return tuple(tuple(sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)) for i in range(3))


def mv(a, v):
    return tuple(sum(a[i][k] * v[k] for k in range(3)) for i in range(3))


def add(a, b):
    return tuple(x + y for x, y in zip(a, b))


def head_cam(p, tool):
    arm = mat_euler(*p["ar"])
    t = mat_euler(*p["tr"])
    return add(p["ap"], mv(arm, add(p["tp"], mv(t, HEAD[tool]))))


def grip_cam(p):
    return add(p["ap"], mv(mat_euler(*p["ar"]), p["tp"]))


def screen(v):
    z = max(-v[2], 0.02)
    return (v[0] / z / (TAN * ASP), v[1] / z / TAN)


# --- кривая через опорные позы по p (натуральный кубический сплайн, C2) ---------------------------
_SPL = {}


def _second(ps, ys):
    """Вторые производные натурального сплайна в узлах (на концах ноль), метод прогонки."""
    n = len(ps)
    if n < 3:
        return [0.0] * n
    a, b, c, d = [0.0] * n, [1.0] * n, [0.0] * n, [0.0] * n
    for i in range(1, n - 1):
        h0, h1 = ps[i] - ps[i - 1], ps[i + 1] - ps[i]
        a[i], b[i], c[i] = h0 / 6, (h0 + h1) / 3, h1 / 6
        d[i] = (ys[i + 1] - ys[i]) / h1 - (ys[i] - ys[i - 1]) / h0
    for i in range(1, n):
        w = a[i] / b[i - 1]
        b[i] -= w * c[i - 1]
        d[i] -= w * d[i - 1]
    m = [0.0] * n
    m[n - 1] = d[n - 1] / b[n - 1]
    for i in range(n - 2, -1, -1):
        m[i] = (d[i] - c[i] * m[i + 1]) / b[i]
    return m


def through(anchors, p):
    """anchors: [(p, поза)], p по возрастанию. Гладкая кривая каждого канала: натуральный
    кубический сплайн — непрерывны и скорость, и ускорение (C2), излома в опорах нет."""
    ps = [q[0] for q in anchors]
    n = len(anchors)
    if p <= ps[0]:
        return anchors[0][1]
    if p >= ps[-1]:
        return anchors[-1][1]
    i = max(j for j in range(n - 1) if ps[j] <= p)
    h = ps[i + 1] - ps[i]
    key = id(anchors)
    if key not in _SPL or _SPL[key][0] is not anchors:
        sec = {ch: [_second(ps, [q[1][ch][c] for q in anchors]) for c in range(len(anchors[0][1][ch]))] for ch in anchors[0][1]}
        _SPL[key] = (anchors, sec)
    sec = _SPL[key][1]
    A, B = (ps[i + 1] - p) / h, (p - ps[i]) / h
    out = {}
    for ch in anchors[0][1]:
        ya, yb = anchors[i][1][ch], anchors[i + 1][1][ch]
        out[ch] = tuple(A * ya[c] + B * yb[c] + ((A ** 3 - A) * sec[ch][c][i] + (B ** 3 - B) * sec[ch][c][i + 1]) * h * h / 6 for c in range(len(ya)))
    return out


# --- профили скорости p(u): u — доля времени движения ---------------------------------------------
def launch(v0):
    """Старт С ХОДУ (скорость v0 в долях хода за движение), остановка в конце. Пятая степень:
    ускорение в начале и в конце ноль — на стыке с соседними движениями нет ступеньки."""
    # f = v0·u + a·u³ + b·u⁴ + c·u⁵: f(1) = 1, f'(1) = 0, f''(1) = 0.
    m = ((1, 1, 1), (3, 4, 5), (6, 12, 20))
    r = (1 - v0, -v0, 0)
    det = lambda q: q[0][0] * (q[1][1] * q[2][2] - q[1][2] * q[2][1]) - q[0][1] * (q[1][0] * q[2][2] - q[1][2] * q[2][0]) + q[0][2] * (q[1][0] * q[2][1] - q[1][1] * q[2][0])
    d = det(m)
    co = [det(tuple(tuple(r[i] if j == c else m[i][j] for j in range(3)) for i in range(3))) / d for c in range(3)]
    return lambda u: v0 * u + co[0] * u ** 3 + co[1] * u ** 4 + co[2] * u ** 5


def smooth(u):
    """Smootherstep: скорость и ускорение на концах — ноль."""
    return u * u * u * (u * (u * 6 - 15) + 10)


def settle(u):
    """Возврат: трогается без рывка, мягко садится; скорость и ускорение на концах — ноль."""
    return smooth(u)


def lift(u):
    """Замах: медленный старт, остановка наверху."""
    return smooth(u)


def strike(pi, k=2.2):
    """Удар: разгон (u/ui)^k до доли хода `pi` к кадру удара ui, дальше торможение кривой Эрмита
    пятой степени: продолжает позицию, скорость и ускорение из кадра удара и встаёт с нулевыми
    скоростью и ускорением (рывок конечен, лёгкий перелёт на 1–4% и возврат — естественный пронос)."""
    def f(u, ui=0.72):
        if u <= ui:
            return pi * (u / ui) ** k
        s = (u - ui) / (1 - ui)
        v0 = pi * k / ui * (1 - ui)
        a0 = pi * k * (k - 1) / ui ** 2 * (1 - ui) ** 2
        h0 = 1 - 10 * s ** 3 + 15 * s ** 4 - 6 * s ** 5
        h1 = s - 6 * s ** 3 + 8 * s ** 4 - 3 * s ** 5
        h2 = 0.5 * s * s - 1.5 * s ** 3 + 1.5 * s ** 4 - 0.5 * s ** 5
        h3 = 10 * s ** 3 - 15 * s ** 4 + 6 * s ** 5
        return pi * h0 + v0 * h1 + a0 * h2 + h3
    return f


def hold(u):
    return 0.0


# --- сборка клипа -----------------------------------------------------------------------------
class Move:
    """`conv` — как опору превратить в позу (по умолчанию опоры — уже позы)."""
    def __init__(self, secs, anchors, prof, keys, conv=None):
        self.secs, self.anchors, self.prof, self.keys = secs, anchors, prof, keys
        self.conv = conv or (lambda p: p)

    def at(self, u):
        return self.conv(through(self.anchors, self.prof(u)))


def unwrap(e, prev):
    """Из двух равных наборов углов YXZ (и ±360) — ближайший к прошлому ключу (без скачков)."""
    y, p, r = e
    best = None
    for c in ((y, p, r), (y + 180, 180 - p, r + 180)):
        c = tuple(v + 360 * round((q - v) / 360) for v, q in zip(c, prev))
        d = sum((a - b) ** 2 for a, b in zip(c, prev))
        if best is None or d < best[0]:
            best = (d, c)
    return best[1]


def build(moves):
    """→ (длительность, [(t_сек, поза)])."""
    out, t0 = [], 0.0
    prev = REST
    for mi, m in enumerate(moves):
        # Ключи часто (~8 мс): игра проводит через них кубический сплайн, гладкий по скорости (C1);
        # при частых ключах он почти точно повторяет здешние кривые, и ускорение не скачет на ключах.
        n = max(len(m.keys) - 1, math.ceil(m.secs * KEY_HZ))
        for j, u in enumerate(i / n for i in range(n + 1)):
            if mi > 0 and j == 0:
                continue
            p = dict(m.at(u))
            p["ar"] = unwrap(p["ar"], prev["ar"])
            p["tr"] = unwrap(p["tr"], prev["tr"])
            prev = p
            out.append((t0 + u * m.secs, p))
        t0 += m.secs
    return t0, out


def mirror_pose(p, yc, tc):
    """Зеркало: yaw вокруг yc, roll и x — наоборот; в кисти yaw вокруг tc."""
    return {
        "ap": (2 * REST["ap"][0] - p["ap"][0], p["ap"][1], p["ap"][2]),
        "ar": (2 * yc - p["ar"][0], p["ar"][1], -p["ar"][2]),
        "tp": (-p["tp"][0], p["tp"][1], p["tp"][2]),
        "tr": (2 * tc - p["tr"][0], p["tr"][1], -p["tr"][2]),
    }


def f(v):
    s = f"{v:.3f}".rstrip("0")
    return s + "0" if s.endswith(".") else s


def f3(v):
    return "(" + ", ".join(f(x) for x in v) + ")"


def clip_ron(name, comment, dur, keys, impact, recover, sound, blend=0.08, tool=None):
    lines = [f"        // {comment}", f'        "{name}": (', f"            duration: {f(dur)},", "            spline: true,", f"            blend: {f(blend)},", "            keys: ["]
    for t, p in keys:
        lines.append(f"                (t: {t / dur:.4f}, arm: (pos: {f3(p['ap'])}, rot: {f3(p['ar'])}), tool: (pos: {f3(p['tp'])}, rot: {f3(p['tr'])})),")
    lines.append("            ],")
    lines.append(f'            events: [(0.0, SwingStart), ({impact / dur:.4f}, ImpactFrame), ({impact / dur:.4f}, Sound("{sound}")), (0.97, SwingEnd)],')
    lines.append(f"            recover: {recover / dur:.4f},")
    lines.append(f"            cancel: {recover / dur:.4f},")
    lines.append("        ),")
    if "--print" in sys.argv and tool:
        print(f"{tool} {name}: {dur:.3f} с, удар {impact:.3f} с, ключей {len(keys)}")
        for t, p in keys:
            h, g = screen(head_cam(p, tool)), screen(grip_cam(p))
            print(f"   {t:.3f}  голова ({h[0]:+.2f} {h[1]:+.2f})  кулак ({g[0]:+.2f} {g[1]:+.2f})  плечо {f3(p['ar'])}  кисть {f3(p['tr'])}")
    return "\n".join(lines)


def crossing(tool, t0, t1, moves):
    """Время, когда голова пересекает x = 0 экрана на отрезке [t0, t1] (по плотной выборке)."""
    samples = []
    n = 400
    for i in range(n + 1):
        t = t0 + (t1 - t0) * i / n
        acc = 0.0
        for m in moves:
            if t <= acc + m.secs + 1e-9:
                samples.append((t, screen(head_cam(m.at((t - acc) / m.secs), tool))[0]))
                break
            acc += m.secs
    for (ta, xa), (tb, xb) in zip(samples, samples[1:]):
        if xa * xb <= 0 and xa != xb:
            return ta + (tb - ta) * xa / (xa - xb)
    return (t0 + t1) / 2


# --- поза «по экрану»: плечо задано углами, кисть — куда смотрит голова и куда лезвие --------------
def norm(v):
    l = math.sqrt(sum(x * x for x in v))
    return tuple(x / l for x in v)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def euler_of(m):
    """Обратное к mat_euler (YXZ): → (yaw, pitch, roll) в градусах."""
    pitch = math.degrees(math.asin(max(-1.0, min(1.0, -m[1][2]))))
    yaw = math.degrees(math.atan2(m[0][2], m[2][2]))
    roll = math.degrees(math.atan2(m[1][0], m[1][1]))
    return (yaw, pitch, roll)


def transpose(m):
    return tuple(tuple(m[j][i] for j in range(3)) for i in range(3))


def aim(tool, ap, ar, head, edge, twist=0.0, tp=(0, 0, -0.74)):
    """Поза, где голова инструмента видна в точке экрана `head` (x, y от −1 до 1), лезвие (+X
    инструмента) смотрит по `edge` (оси камеры) и докручено вокруг рукояти на `twist` градусов."""
    p = pose(ap=ap, ar=ar, tp=tp, tr=(0, 0, 0))
    g = grip_cam(p)
    length = math.sqrt(sum(x * x for x in HEAD[tool]))
    r = norm((head[0] * TAN * ASP, head[1] * TAN, -1.0))
    # Точка луча на расстоянии длины инструмента от кулака (дальняя); если не достаёт — ближайшая.
    b = dot(r, g)
    c = dot(g, g) - length * length
    disc = b * b - c
    # Если не достаёт — ближайшая точка луча; переход мягкий (softplus), без излома направления.
    k = 0.004
    soft = k * math.log1p(math.exp(disc / k)) if disc < 20 * k else disc
    t = b + math.sqrt(soft)
    h = tuple(x * t for x in r)
    d = norm(tuple(x - y for x, y in zip(h, g)))
    e = tuple(x - dot(edge, d) * y for x, y in zip(edge, d))
    e = norm(e)
    k = cross(e, d)
    tw = math.radians(twist)
    x = tuple(math.cos(tw) * a1 + math.sin(tw) * a2 for a1, a2 in zip(e, k))
    z = cross(x, d)
    cam = tuple(tuple(v[i] for v in (x, d, z)) for i in range(3))  # столбцы x, d, z
    # Голова не точно на оси рукояти (HEAD): поворот переводит рамку (x_l, ось головы, z_l) в (x, d, z).
    hd = norm(HEAD[tool])
    xl = norm(tuple(a1 - dot((1, 0, 0), hd) * a2 for a1, a2 in zip((1, 0, 0), hd)))
    loc = tuple(tuple(v[i] for v in (xl, hd, cross(xl, hd))) for i in range(3))
    local = mm(transpose(mat_euler(*ar)), mm(cam, transpose(loc)))
    p["tr"] = euler_of(local)
    return p


# --- горизонтальные взмахи (топор, меч, коса): БЕЗ замаха ----------------------------------------
# Опоры слева направо: позиция и углы плеча, где голова на экране, куда лезвие, докрут вокруг рукояти.
H_ANCHORS = {
    # Плечо проходит ~70° (+38 → −32): кулак в конце виден справа внизу. Без докрута лезвия
    # (раньше переворот после удара делал «веер»): лезвие всё время ведёт вперёд.
    "start": ((0.28, -0.32, 0.05), (38, 16, 10), (-0.92, 0.2), (1.0, 0.6, 0.0), 0),
    "imp": ((0.27, -0.35, 0.02), (-2, -5, 0), (0.0, 0.04), (1.0, 0.0, -0.2), 0),
    "mid2": ((0.30, -0.37, 0.03), (-22, -12, -6), (0.6, -0.22), (1.0, -0.1, -0.1), 0),
    "end": ((0.31, -0.38, 0.05), (-32, -20, -9), (0.85, -0.45), (1.0, -0.2, 0.0), 0),
    "back": ((0.28, -0.32, 0.06), (44, 19, 12), (-0.95, 0.3), (1.0, 0.6, 0.0), 5),
}
# После удара инструмент уходит вниз за кадр и снова «появляется» в руке снизу (без обратного взмаха).
LOW = pose(ap=(0.32, -0.62, 0.10), ar=(-12, -40, 0))
DROP_SECS, RISE_SECS = 0.10, 0.15


def reappear(last):
    """Из последней позы удара вниз за кадр, оттуда подъём в покой."""
    return [Move(DROP_SECS, [(0, last), (1, dict(LOW, tp=last["tp"], tr=last["tr"]))], smooth, [0, 0.5, 1]),
            Move(RISE_SECS, [(0, dict(LOW, tp=last["tp"], tr=last["tr"])), (1, REST)], settle, [0, 0.3, 0.6, 1])]


YC = 4.0  # середина рыскания плеча (зеркало R→L)


def rest_params(tool):
    m = mm(mat_euler(*REST["ar"]), mat_euler(*REST["tr"]))
    hd = norm(HEAD[tool])
    xl = norm(tuple(a1 - dot((1, 0, 0), hd) * a2 for a1, a2 in zip((1, 0, 0), hd)))
    return {"ap": REST["ap"], "ar": REST["ar"], "tp": REST["tp"], "head": screen(head_cam(REST, tool)),
            "edge": mv(m, xl), "tw": (0.0,)}


def h_params(tool, name, amp, side):
    """Опора горизонтального взмаха в «экранных» параметрах (между опорами меняются плавно)."""
    ap, ar, head, edge, tw = H_ANCHORS[name]
    r = rest_params(tool)
    k = {"ap": ap, "ar": ar, "tp": (0, 0, -0.74), "head": head, "edge": norm(edge), "tw": (tw,)}
    k = {ch: lerp3(r[ch], k[ch], amp) if len(k[ch]) == 3 else tuple(a + (b - a) * amp for a, b in zip(r[ch], k[ch])) for ch in k}
    k["edge"] = norm(edge)
    if side < 0:
        k["ap"] = (2 * REST["ap"][0] - k["ap"][0], k["ap"][1], k["ap"][2])
        k["ar"] = (2 * YC - k["ar"][0], k["ar"][1], -k["ar"][2])
        k["head"] = (-k["head"][0], k["head"][1])
        k["edge"] = (-k["edge"][0], k["edge"][1], k["edge"][2])
        k["tw"] = (-k["tw"][0],)
    return k


def h_conv(tool):
    return lambda k: aim(tool, k["ap"], k["ar"], k["head"], k["edge"], k["tw"][0], k["tp"])


def horizontal(tool, strike_secs, amp=1.0, rec_secs=0.2, windup=0.0, v0=0.25, side=1):
    """Слева направо (side = 1) или зеркально справа налево (−1): старт сразу сбоку вверху, дуга
    через прицел, пронос вниз в другую сторону, мягкий возврат. amp — доля размаха (коса 0,6),
    windup — короткий замах (коса вариант 2), с."""
    start, imp, mid2, end = (h_params(tool, n, amp, side) for n in ("start", "imp", "mid2", "end"))
    rest = rest_params(tool)
    if side < 0:
        # Та же поза покоя, но записанная как «лезвие −X, докрут 180°»: направление лезвия в опорах
        # R→L смотрит влево, и при возврате не проходит через ноль (иначе инструмент крутанётся рывком).
        rest = dict(rest, edge=tuple(-x for x in rest["edge"]), tw=(-180.0,))
    cv = h_conv(tool)
    moves = []
    if windup > 0:
        back = h_params(tool, "back", amp, side)
        moves.append(Move(windup, [(0, rest), (1, back)], smooth, [0, 0.4, 0.75, 1], cv))
        moves.append(Move(strike_secs, [(0, back), (0.12, start), (0.5, imp), (0.82, mid2), (1, end)], launch(0.0), [0, 0.18, 0.32, 0.44, 0.54, 0.64, 0.76, 0.88, 1], cv))
    else:
        moves.append(Move(strike_secs, [(0, start), (0.5, imp), (0.82, mid2), (1, end)], launch(v0), [0, 0.12, 0.24, 0.36, 0.46, 0.56, 0.68, 0.82, 1], cv))
    moves += reappear(cv(end))
    dur, keys = build(moves)
    impact = crossing(tool, windup, windup + strike_secs, moves)
    return dur, keys, impact, windup + strike_secs


def mirror_clip(keys, yc=4.0, tc=10.0):
    return [(t, mirror_pose(p, yc, tc)) for t, p in keys]


# --- сверху вниз (кирка, молот, топор по пальме) ----------------------------------------------------
def overhead(tool, wind=0.0, strike_secs=0.16, rec=0.26, heavy=1.0):
    """Без замаха: старт сразу из невысокой верхней позы (вливание из покоя — blend клипа), удар вниз,
    потом инструмент уходит за кадр и снова появляется в руке."""
    top = pose(ap=(0.30, -0.30, 0.06), ar=(4, 18, -4), tp=(0, 0, -0.66), tr=(8, 22, -3))
    imp = pose(ap=(0.29, -0.37, -0.02), ar=(19, -2, 0), tp=(0, 0, -0.80), tr=(2, -58, 2))
    over = pose(ap=(0.29, -0.39, -0.03), ar=(20, -12, 2), tp=(0, 0, -0.80), tr=(2, -78, 3))
    moves = [
        Move(strike_secs, [(0, top), (0.4, pose(ap=(0.30, -0.32, 0.04), ar=(9, 10, -2), tp=(0, 0, -0.72), tr=(5, -10, 0))), (0.8, imp), (1, over)], strike(0.8, 1.6 * heavy), [0, 0.3, 0.5, 0.64, 0.72, 0.84, 1]),
    ] + reappear(over)
    dur, keys = build(moves)
    return dur, keys, 0.72 * strike_secs, strike_secs + DROP_SECS


# --- тычок (кирка, топор по пальме) -------------------------------------------------------------------
def thrust(tool):
    """Без отвода: сразу вперёд из покоя, остриё входит, держится 2 кадра, выходит, уходит за кадр и
    снова появляется в руке."""
    embed = pose(ap=(0.27, -0.36, -0.20), ar=(8, 6, 0), tp=(0, 0, -0.78), tr=(4, -84, 0))
    out = pose(ap=(0.30, -0.35, 0.04), ar=(0, -2, 0), tp=(0, 0, -0.70), tr=(10, -55, 0))
    moves = [
        Move(0.12, [(0, REST), (0.5, pose(ap=(0.29, -0.345, -0.06), ar=(2, 2, -1), tp=(0, 0, -0.74), tr=(10, -50, 0))), (1, embed)], strike(0.8, 1.6), [0, 0.3, 0.5, 0.65, 0.72, 0.86, 1]),
        Move(0.035, [(0, embed), (1, embed)], hold, [0, 1]),
        Move(0.10, [(0, embed), (1, out)], smooth, [0, 0.35, 0.7, 1]),
    ] + reappear(out)
    dur, keys = build(moves)
    return dur, keys, 0.72 * 0.12, 0.12 + 0.035 + 0.05


# --- файлы ----------------------------------------------------------------------------------------------
FEEL = {
    "hammer": "mass: 3.0, length: 0.8, swing_speed: 1.0, spring_hz: 7.0, spring_damp: 0.8, lead_arm: 0.05, lead_forearm: 0.025, recoil: 9.0, stick: 0.4, body: 0.025, camera: 0.8",
    "axe": "mass: 1.6, length: 0.75, swing_speed: 1.0, spring_hz: 12.0, spring_damp: 0.6, lead_arm: 0.04, lead_forearm: 0.02, recoil: 6.0, stick: 0.6, body: 0.02, camera: 0.7",
    "sword": "mass: 0.9, length: 0.8, swing_speed: 1.0, spring_hz: 16.0, spring_damp: 0.65, lead_arm: 0.025, lead_forearm: 0.012, recoil: 3.5, stick: 0.3, body: 0.015, camera: 0.6",
    "scythe": "mass: 1.1, length: 0.9, swing_speed: 1.0, spring_hz: 11.0, spring_damp: 0.6, lead_arm: 0.035, lead_forearm: 0.018, recoil: 4.0, stick: 0.3, body: 0.015, camera: 0.6",
    "pickaxe": "mass: 1.9, length: 0.75, swing_speed: 1.0, spring_hz: 12.0, spring_damp: 0.6, lead_arm: 0.045, lead_forearm: 0.022, recoil: 7.5, stick: 0.7, body: 0.02, camera: 0.7",
}

HEADER = """#![enable(implicit_some)]
// {title}
// СГЕНЕРИРОВАНО: python tools/swing_gen.py (позы — углами плеча и кисти по заданию docs/archive/SWING_REDO2.md;
// ручные правки здесь перезапишутся). Формат и оси — src/viewmodel/clip.rs, «живость» — feel.rs.
// arm — плечо (позиция в осях камеры, поворот); tool — хват (pos — где кулак в осях руки, rot — поворот
// инструмента в кулаке). Углы (yaw, pitch, roll) в градусах: yaw + влево, pitch + вверх, roll + верх влево.
// spline: true — через ключи идёт гладкий сплайн (скорость на ключах непрерывна).
(
    rest: (
        arm: (pos: (0.3, -0.35, 0.05), rot: (-8.0, 0.0, 0.0)),
        tool: (pos: (0.0, 0.0, -0.72), rot: (18.0, -15.0, 0.0)),
    ),
    amplitude: 1.0,
    speed: 1.0,
    policy: {policy},
    variations: {variations},{tree}
    hit: {hit},
    // Через сколько секунд после удара чередование начинается заново (слева направо); 0 — всегда по очереди.
    reset_after: {reset},
    // Вес и инерция: масса (кг), длина (м), пружина инструмента в кисти, опережение плеча и предплечья (с),
    // отдача на камне (°), «вязнет» после удара (0..1), перенос веса (м), доворот камеры (°).
    feel: ({feel}),
    clips: {{
"""


def tool_file(tool, title, policy, variations, hit, clips, tree="", reset=0.0):
    text = HEADER.format(title=title, policy=policy, variations=variations, hit=hit, feel=FEEL[tool], tree=tree, reset=f(reset))
    text += "\n".join(clips) + "\n    },\n)\n"
    path = os.path.join(ROOT, "assets", "animations", f"{tool}.ron")
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def horizontal_pair(tool, secs, amp=1.0, sound="swing"):
    dur, keys, imp, rec = horizontal(tool, secs, amp)
    lr = clip_ron("swing_lr", "Слева направо: сразу из левого верха (без замаха), дуга через прицел, пронос вправо вниз.", dur, keys, imp, rec, sound, 0.06, tool)
    dur, keys, imp, rec = horizontal(tool, secs, amp, side=-1)
    rl = clip_ron("swing_rl", "Справа налево: зеркало, начинается там, где кончился прошлый удар (справа).", dur, keys, imp, rec, sound, 0.06, tool)
    return lr, rl


def main():
    # Топор: по воздуху и существам — горизонтальные взмахи; по пальме — тычок и удар сверху.
    lr, rl = horizontal_pair("axe", 0.30, sound="axe_swing")
    d, k, i, r = thrust("axe")
    stab = clip_ron("chop_stab", "По пальме: короткий отвод назад и тычок в ствол.", d, k, i, r, "axe_chop", 0.08, "axe")
    d, k, i, r = overhead("axe", 0.16, 0.16, 0.26, 1.0)
    over = clip_ron("chop_overhead", "По пальме: подъём над плечом и удар сверху в ствол.", d, k, i, r, "axe_chop", 0.08, "axe")
    tool_file("axe", "Топор: по воздуху и существам — взмахи слева направо и справа налево по очереди; по пальме — тычок и удар сверху.",
              "Alternate", '["swing_lr"]', "Arc(100.0, 3.2)", [lr, rl, stab, over], tree='\n    on_tree: ["chop_stab", "chop_overhead"],\n    tree_policy: Alternate,', reset=0.6)

    lr, rl = horizontal_pair("sword", 0.22, sound="sword_swing")
    tool_file("sword", "Меч: только горизонтальные взмахи, слева направо и справа налево по очереди.", "Alternate", '["swing_lr"]', "Arc(110.0, 3.0)", [lr, rl], reset=0.6)

    # Коса: слева направо на 60% размаха; второй вариант — меньше, быстрее (130%), короткий замах 80 мс.
    d, k, i, r = horizontal("scythe", 0.32, amp=0.6)
    a = clip_ron("sweep_lr", "Слева направо, 60% размаха, без замаха.", d, k, i, r, "scythe_swing", 0.05, "scythe")
    d, k, i, r = horizontal("scythe", 0.32 / 1.3, amp=0.45, rec_secs=0.2 / 1.3, windup=0.0)
    b = clip_ron("flick", "Короткий: меньше и на 30% быстрее, без замаха.", d, k, i, r, "scythe_swing", 0.05, "scythe")
    tool_file("scythe", "Коса: широкий взмах слева направо и короткий быстрый взмах по очереди.", "Alternate", '["sweep_lr", "flick"]', "Arc(90.0, 3.2)", [a, b])

    d, k, i, r = overhead("pickaxe")
    o = clip_ron("overhead", "Сверху: подъём, голова за плечо (0,15 с), быстрый удар сверху вниз, пик скорости в кадре удара.", d, k, i, r, "pick_hit", 0.08, "pickaxe")
    d, k, i, r = thrust("pickaxe")
    t = clip_ron("thrust", "Тычок: отвод назад по +Z, удар вперёд с наклоном вниз, остриё встаёт на 2 кадра и плавно выходит.", d, k, i, r, "pick_hit", 0.08, "pickaxe")
    tool_file("pickaxe", "Кирка: сверху и тычком (политика — Alternate | ByTargetNormal | Random).", "Alternate", '["overhead", "thrust"]', "Ray(4.0)", [o, t])

    d, k, i, r = overhead("hammer", 0.22, 0.18, 0.34, 1.25)
    h = clip_ron("overhead", "Сверху: как кирка, но тяжелее и медленнее (замах 0,22 с, удар 0,18 с, долгий возврат).", d, k, i, r, "hammer_hit", 0.1, "hammer")
    tool_file("hammer", "Молот: тяжёлый удар сверху (в шахте — ход 3×3 вперёд).", "Alternate", '["overhead"]', "Ray(4.0)", [h])


if __name__ == "__main__":
    main()
