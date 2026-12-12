"""Убрать тихое начало звука: файл начинается за 6 мс до места, где громкость доходит до 20 % пика.

Зачем (правки 2026-12-12c): у прыжка, приземления и падения удар был через 0,08–0,25 с после начала
файла (silenceremove в sfx_fetch режет только почти полную тишину), и звук казался запоздалым.
Запуск: python tools/sfx_trim.py jump land fall ...  (имена без _n.ogg; все варианты).
"""
import glob, os, subprocess, sys

import numpy as np

SFX = os.path.join(os.path.dirname(__file__), "..", "assets", "sfx")
RATE = 44100


def onset(path, level=0.2):
    raw = subprocess.run(["ffmpeg", "-v", "quiet", "-i", path, "-ac", "1", "-ar", str(RATE), "-f", "s16le", "-"],
                         capture_output=True, check=True).stdout
    a = np.abs(np.frombuffer(raw, dtype=np.int16).astype(float))
    if a.size == 0 or a.max() == 0:
        return 0.0
    return max(0.0, int(np.argmax(a > a.max() * level)) / RATE - 0.006)


def trim(path):
    start = onset(path)
    if start < 0.01:
        return 0.0
    tmp = path + ".tmp.ogg"
    af = f"atrim=start={start:.4f},asetpts=PTS-STARTPTS,afade=t=in:d=0.004"
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", path, "-af", af,
                    "-c:a", "libvorbis", "-q:a", "5", tmp], check=True)
    os.replace(tmp, path)
    return start


def main():
    for name in sys.argv[1:]:
        for f in sorted(glob.glob(os.path.join(SFX, f"{name}_*.ogg"))):
            cut = trim(f)
            print(f"{os.path.basename(f)}: -{cut * 1000:.0f} мс")


if __name__ == "__main__":
    main()
