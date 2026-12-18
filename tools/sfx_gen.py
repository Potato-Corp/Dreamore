"""Синтез звуков Dreamore: assets/sfx/<имя>_<n>.ogg (варианты 1..N).

Запуск: python tools/sfx_gen.py  (нужен ffmpeg в PATH). Только стандартная библиотека.
Каждый звук — функция от генератора случайных чисел: варианты отличаются частотами и шумом.
"""
import math, os, random, struct, subprocess, sys, tempfile, wave

SR = 44100
OUT = os.path.join(os.path.dirname(__file__), "..", "assets", "sfx")


def n(sec):
    return int(sec * SR)


def noise(r, sec):
    return [r.uniform(-1, 1) for _ in range(n(sec))]


def lowpass(x, cut):
    """Однополюсный ФНЧ; cut — число или функция от доли 0..1."""
    y, out, L = 0.0, [], len(x)
    for i, v in enumerate(x):
        c = cut(i / L) if callable(cut) else cut
        a = 1 - math.exp(-2 * math.pi * c / SR)
        y += a * (v - y)
        out.append(y)
    return out


def highpass(x, cut):
    lp = lowpass(x, cut)
    return [a - b for a, b in zip(x, lp)]


def bandpass(x, f, q=4.0):
    w = 2 * math.pi * f / SR
    al = math.sin(w) / (2 * q)
    b0, b2, a0, a1, a2 = al, -al, 1 + al, -2 * math.cos(w), 1 - al
    x1 = x2 = y1 = y2 = 0.0
    out = []
    for v in x:
        y = (b0 * v + b2 * x2 - a1 * y1 - a2 * y2) / a0
        x2, x1, y2, y1 = x1, v, y1, y
        out.append(y)
    return out


def env(L, attack, decay):
    """Огибающая: быстрая атака и экспоненциальный спад (decay — секунды до 1/e)."""
    a = max(1, n(attack))
    return [(i / a) if i < a else math.exp(-(i - a) / (decay * SR)) for i in range(L)]


def tone(sec, f0, f1=None, decay=0.1, attack=0.002, shape=math.sin):
    f1 = f0 if f1 is None else f1
    L, ph, out = n(sec), 0.0, []
    e = env(L, attack, decay)
    for i in range(L):
        f = f0 + (f1 - f0) * (i / L)
        ph += 2 * math.pi * f / SR
        out.append(shape(ph) * e[i])
    return out


def mix(*parts, at=None):
    at = at or [0] * len(parts)
    L = max(len(p) + n(o) for p, o in zip(parts, at))
    out = [0.0] * L
    for p, o in zip(parts, at):
        s = n(o)
        for i, v in enumerate(p):
            out[s + i] += v
    return out


def gain(x, k):
    return [v * k for v in x]


def shaped(x, e):
    return [v * w for v, w in zip(x, e)]


def bubble(r, f):
    """Пузырёк: короткий синус, частота растёт."""
    return tone(r.uniform(0.03, 0.06), f, f * r.uniform(1.6, 2.2), decay=0.02)


# ---------- звуки ----------

def jump(r):
    x = noise(r, 0.14)
    x = shaped(bandpass(x, r.uniform(700, 1000), 1.2), env(len(x), 0.02, 0.04))
    return mix(gain(x, 1.2), gain(tone(0.08, 140, 90, decay=0.03), 0.35))


def land(r):
    thud = tone(0.18, r.uniform(75, 90), 45, decay=0.05)
    x = noise(r, 0.08)
    x = shaped(lowpass(x, 900), env(len(x), 0.001, 0.02))
    return mix(thud, gain(x, 0.9))


def pick_rock(r):
    base = r.uniform(1700, 2100)
    parts = [tone(0.35, base * k, decay=r.uniform(0.04, 0.09) / k ** 0.5) for k in (1.0, 1.51, 2.13, 2.78)]
    ring = mix(*[gain(p, a) for p, a in zip(parts, (0.5, 0.35, 0.25, 0.15))])
    x = noise(r, 0.05)
    click = shaped(highpass(x, 2500), env(len(x), 0.0005, 0.008))
    thud = tone(0.1, 160, 90, decay=0.025)
    return mix(ring, gain(click, 0.8), gain(thud, 0.5))


def pick_wood(r):
    f = r.uniform(210, 280)
    body = mix(tone(0.15, f, f * 0.85, decay=0.035), gain(tone(0.12, f * 2.3, decay=0.02), 0.4))
    x = noise(r, 0.06)
    knock = shaped(bandpass(x, 1400, 1.5), env(len(x), 0.0005, 0.012))
    return mix(body, gain(knock, 1.3))


def pick_dirt(r):
    x = noise(r, 0.16)
    x = shaped(lowpass(x, r.uniform(700, 1100)), env(len(x), 0.002, 0.045))
    return mix(gain(x, 1.6), gain(tone(0.1, 110, 70, decay=0.03), 0.5))


def grass(r):
    x = noise(r, 0.2)
    L = len(x)
    e = [math.sin(math.pi * i / L) ** 2 for i in range(L)]
    return gain(shaped(highpass(x, r.uniform(2500, 3500)), e), 0.9)


def pickup(r):
    f = r.uniform(620, 720)
    return mix(tone(0.07, f, f * 1.8, decay=0.03), gain(tone(0.08, f * 1.5, f * 2.4, decay=0.03), 0.7), at=[0, 0.055])


def hurt(r):
    f = r.uniform(170, 210)
    grunt = tone(0.22, f, f * 0.65, decay=0.07, shape=lambda p: math.tanh(2.5 * math.sin(p)))
    grunt = lowpass(grunt, 1200)
    return mix(gain(grunt, 0.8), land(r))


def fall(r):
    thud = tone(0.35, r.uniform(55, 65), 35, decay=0.09)
    x = noise(r, 0.2)
    crunch = shaped(bandpass(x, 600, 0.8), env(len(x), 0.001, 0.05))
    return mix(gain(thud, 1.1), gain(crunch, 1.4), gain(hurt(r), 0.6), at=[0, 0, 0.04])


def hunger(r):
    L, ph, out = n(0.9), 0.0, []
    base, wob = r.uniform(80, 100), r.uniform(14, 22)
    for i in range(L):
        t = i / SR
        f = base * (1 + 0.25 * math.sin(2 * math.pi * 3 * t)) * (1 - 0.3 * i / L)
        ph += 2 * math.pi * f / SR
        am = 0.5 + 0.5 * math.sin(2 * math.pi * wob * t)
        out.append(math.tanh(2 * math.sin(ph)) * am * math.sin(math.pi * i / L))
    return gain(lowpass(out, 500), 1.2)


def gasp(r):
    parts, at = [], []
    for _ in range(r.randint(5, 8)):
        parts.append(gain(bubble(r, r.uniform(350, 700)), r.uniform(0.4, 0.8)))
        at.append(r.uniform(0, 0.45))
    return mix(*parts, at=at)


def splash(r, big=True):
    sec = 0.6 if big else 0.28
    x = noise(r, sec)
    top = 6000 if big else 4500
    x = lowpass(x, lambda u: top * (1 - u) + 500 * u)
    x = shaped(x, env(len(x), 0.004, sec / 4))
    parts, at = [gain(x, 1.6)], [0]
    for _ in range(r.randint(4, 7) if big else r.randint(2, 3)):
        parts.append(gain(bubble(r, r.uniform(500, 1100)), 0.35))
        at.append(r.uniform(0.05, sec))
    return mix(*parts, at=at)


def level_ten(r):
    """Каждый десятый уровень: четыре колокольчика вверх и светлый аккорд с искрами. Мелодия своя."""
    def bell(f, sec, decay):
        return mix(gain(tone(sec, f, decay=decay), 1.0), gain(tone(sec, f * 2.0, decay=decay * 0.6), 0.35), gain(tone(sec, f * 3.01, decay=decay * 0.3), 0.16))

    notes = [523.25, 659.26, 783.99, 987.77]
    parts = [gain(bell(f, 0.6, 0.16), 0.6) for f in notes]
    at = [0.11 * i for i in range(len(notes))]
    for f, k in ((523.25, 0.5), (783.99, 0.5), (1046.5, 0.7), (1318.5, 0.45)):
        parts.append(gain(bell(f, 1.5, 0.42), k))
        at.append(0.46)
    for i in range(7):
        parts.append(gain(tone(0.25, r.choice([2093.0, 2637.0, 3136.0]), decay=0.05), 0.10))
        at.append(0.55 + 0.11 * i)
    return mix(*parts, at=at)


SOUNDS = {
    "level_ten": (level_ten, 1),
    "jump": (jump, 3),
    "land": (land, 3),
    "pick_rock": (pick_rock, 4),
    "pick_wood": (pick_wood, 3),
    "pick_dirt": (pick_dirt, 3),
    "grass": (grass, 3),
    "pickup": (pickup, 3),
    "hurt": (hurt, 3),
    "fall": (fall, 2),
    "hunger": (hunger, 2),
    "gasp": (gasp, 3),
    "splash": (lambda r: splash(r, True), 3),
    "splash_small": (lambda r: splash(r, False), 3),
}


def write(name, x):
    peak = max(1e-9, max(abs(v) for v in x))
    x = [v / peak * 0.85 for v in x]
    fade = min(len(x), n(0.01))
    for i in range(fade):
        x[-1 - i] *= i / fade
    tmp = os.path.join(tempfile.gettempdir(), f"dreamore_{name}.wav")
    with wave.open(tmp, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(b"".join(struct.pack("<h", int(v * 32767)) for v in x))
    out = os.path.join(OUT, f"{name}.ogg")
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", tmp, "-c:a", "libvorbis", "-q:a", "5", out], check=True)
    os.remove(tmp)


def main():
    os.makedirs(OUT, exist_ok=True)
    only = set(sys.argv[1:])
    for name, (fn, count) in SOUNDS.items():
        if only and name not in only:
            continue
        for k in range(1, count + 1):
            write(f"{name}_{k}", fn(random.Random(f"{name}{k}")))
        print(name, count)


if __name__ == "__main__":
    main()
