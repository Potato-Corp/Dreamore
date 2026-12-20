"""Звуки Царь-Древа (Update 6.2, этап 8): петля листвы с тихим гулом и звон спор.

Всё синтезировано здесь, чужих записей нет. python tools/sfx_king.py (нужны numpy и ffmpeg).
"""
import os, subprocess, tempfile, wave

import numpy as np

OUT = os.path.join(os.path.dirname(__file__), "..", "assets", "sfx")
SR = 44100
rng = np.random.default_rng(62)


def save(name, x, peak):
    x = x / np.abs(x).max() * peak
    path = os.path.join(tempfile.mkdtemp(), name + ".wav")
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes((x * 32767).astype("<i2").tobytes())
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", path, "-c:a", "libvorbis", "-q:a", "5",
                    os.path.join(OUT, name + ".ogg")], check=True)


def noise(n, lo, hi, slope):
    """Шум с мягкими краями полосы, собранный из частот: замкнут по кругу, шва у петли нет."""
    f = np.fft.rfftfreq(n, 1 / SR)
    ff = np.maximum(f, 1.0)
    amp = 1 / (1 + (lo / ff) ** 4) / (1 + (ff / hi) ** 4) * (ff / 1000) ** slope
    x = np.fft.irfft(amp * np.exp(2j * np.pi * rng.random(len(f))), n)
    return x / x.std()


def wander(n, top):
    """Медленная волна 0..1 из целых периодов."""
    t = np.arange(n) / n
    x = sum(np.sin(2 * np.pi * (k * t + rng.random())) / k ** 0.5 for k in range(1, top))
    return (x - x.min()) / (x.max() - x.min())


def grove():
    secs = 26
    n = SR * secs
    t = np.arange(n) / n
    # Листва: две полосы, каждая накатывает по-своему; мелкая дрожь — шорох отдельных листьев.
    leaves = noise(n, 1400, 5200, -0.6) * (0.25 + 0.75 * wander(n, 9) ** 1.5)
    crisp = noise(n, 3500, 9000, -0.5) * (0.1 + 0.9 * wander(n, 14) ** 2.5) * (0.6 + 0.4 * wander(n, 400))
    air = noise(n, 120, 420, -0.4) * (0.5 + 0.5 * wander(n, 6))
    # Гул: тёплый мягкий аккорд, ноты всплывают по очереди.
    hum = np.zeros(n)
    for hz, vol in [(98.0, 1.0), (146.83, 0.7), (196.0, 0.55), (246.94, 0.3), (293.66, 0.22)]:
        for off in (-1, 1):
            cycles = round(hz * secs) + off * 2
            hum += vol * np.sin(2 * np.pi * (cycles * t + rng.random())) * (0.35 + 0.65 * wander(n, 5))
    return 0.55 * leaves + 0.22 * crisp + 0.22 * air + 0.16 * hum


def spore(hz):
    n = int(SR * 2.6)
    t = np.arange(n) / SR
    x = np.zeros(n)
    for mul, vol, tau in [(1.0, 1.0, 0.75), (2.0, 0.22, 0.45), (3.01, 0.10, 0.22), (1.5, 0.28, 0.9)]:
        x += vol * np.sin(2 * np.pi * hz * mul * t + 0.25 * np.sin(2 * np.pi * 4.5 * t)) * np.exp(-t / tau)
    breath = noise(n, hz * 1.5, hz * 5, -0.5) * np.exp(-t / 0.10) * 0.05
    x = (x + breath) * (1 - np.exp(-t / 0.018))
    # Лёгкое эхо под кроной.
    for d, k in [(0.17, 0.28), (0.31, 0.16), (0.47, 0.09)]:
        s = int(d * SR)
        x[s:] += k * x[:-s]
    return x * np.minimum(1, (t[-1] - t) / 0.3)


save("king_tree_1", grove(), 0.6)
for k, hz in enumerate([587.33, 739.99, 880.0, 987.77], 1):
    save(f"spore_{k}", spore(hz), 0.7)

src = os.path.join(OUT, "SOURCES.txt")
text = open(src, encoding="utf-8", newline="").read()
nl = "\r\n" if "\r\n" in text else "\n"
for f in ["king_tree_1.ogg"] + [f"spore_{k}.ogg" for k in range(1, 5)]:
    if f not in text:
        text = text.rstrip() + nl + f"{f}\tсинтез tools/sfx_king.py\tDreamore\t-\tсвоё" + nl
open(src, "w", encoding="utf-8", newline="").write(text)
