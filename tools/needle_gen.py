"""Игла на пластинке: запись касания (CC0) плюс шорох дорожки и щелчки винила до начала песни.

Запуск один раз: python tools/needle_gen.py  (берёт record_start_*.ogg из коммита 51f4028, пишет в assets/sfx).
"""
import os, subprocess
import numpy as np

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
RATE, SECS = 44100, 2.0


def band(x, lo, hi):
    f = np.fft.rfft(x)
    w = np.fft.rfftfreq(x.size, 1 / RATE)
    f *= 1 / (1 + (lo / np.maximum(w, 1)) ** 4) / (1 + (w / hi) ** 4)
    y = np.fft.irfft(f, x.size)
    return y / np.abs(y).max()


def main():
    for k in (1, 2):
        name = f"assets/sfx/record_start_{k}.ogg"
        old = subprocess.run(["git", "show", f"51f4028:{name}"], cwd=ROOT, capture_output=True, check=True).stdout
        raw = subprocess.run(["ffmpeg", "-v", "error", "-i", "-", "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"],
                             input=old, capture_output=True, check=True).stdout
        n = int(RATE * SECS)
        drop = np.zeros(n)
        a = np.frombuffer(raw, dtype=np.float32)[:n]
        drop[: a.size] = a / np.abs(a).max()
        rng = np.random.default_rng(40 + k)
        t = np.arange(n) / RATE
        # Игла скользит к дорожке: короткий скрип-шорох, дальше ровное шуршание.
        scrape = band(rng.standard_normal(n), 900, 4200) * np.exp(-((t - 0.28) / 0.13) ** 2) * (0.7 + 0.3 * np.sin(t * 2 * np.pi * 31))
        hiss = band(rng.standard_normal(n), 500, 6500) * np.clip((t - 0.2) / 0.3, 0, 1) * (0.8 + 0.2 * np.sin(t * 2 * np.pi / 1.8))
        pops = np.zeros(n)
        for at in rng.uniform(0.3, SECS - 0.1, 34):
            i, m = int(at * RATE), int(RATE * rng.uniform(0.001, 0.004))
            pops[i : i + m] += rng.standard_normal(m) * np.exp(-np.arange(m) / m * 5) * rng.uniform(0.2, 1.0)
        pops = band(pops, 700, 7000)
        out = 0.75 * drop + 0.62 * scrape + 0.17 * hiss + 0.40 * pops
        out *= np.clip((SECS - t) / 0.35, 0, 1) * 0.85 / np.abs(out).max()
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "f32le", "-ar", str(RATE), "-ac", "1", "-i", "-",
                        "-c:a", "libvorbis", "-q:a", "5", os.path.join(ROOT, name)],
                       input=out.astype(np.float32).tobytes(), check=True)


main()
