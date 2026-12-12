"""Фоновые петли (волны, подводный фон, лифт): длинный кусок исходника, конец плавно перетекает в начало,
поэтому при повторе нет щелчка и шва. Источник — превью freesound (CC0) по id из assets/sfx/SOURCES.txt.

python tools/sfx_loop.py [имя ...]
"""
import json, os, subprocess, sys, tempfile, urllib.request

sys.path.insert(0, os.path.dirname(__file__))
from sfx_audition import api, retry, OUT  # noqa: E402

# файл: (id на freesound, длина петли, длина перехода, сек)
LOOPS = {
    "waves_1": (376796, 30.0, 3.0),
    "waves_2": (360562, 30.0, 3.0),
    "underwater_1": (504641, 30.0, 3.0),
    "lift_1": (328760, 8.0, 1.0),
    "hatch_smoke_1": (234782, 1.0, 0.35),  # исходник 1,5 с
    "fire_1": (350757, 20.0, 2.0),  # костёр, правки 2026-12-11b этап E
}


def duration(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "json", path],
                         capture_output=True, text=True, check=True).stdout
    return float(json.loads(out)["format"]["duration"])


def main():
    tmp = tempfile.mkdtemp()
    only = set(sys.argv[1:])
    for name, (sid, want, x) in LOOPS.items():
        if only and name not in only:
            continue
        info = api(f"sounds/{sid}/", fields="previews,duration")
        raw = os.path.join(tmp, f"{sid}.ogg")
        retry(urllib.request.urlretrieve, info["previews"]["preview-hq-ogg"], raw)
        end = min(want + x, duration(raw) - 0.3)
        body = end - x  # петля [x, end): переход в конце = хвост [end-x, end) поверх начала [0, x)
        fc = (
            f"[0:a]aformat=channel_layouts=mono,asplit=3[a][b][c];"
            f"[a]atrim={x}:{end - x},asetpts=PTS-STARTPTS[body];"
            f"[b]atrim={end - x}:{end},asetpts=PTS-STARTPTS,afade=t=out:st=0:d={x}[tail];"
            f"[c]atrim=0:{x},asetpts=PTS-STARTPTS,afade=t=in:st=0:d={x}[head];"
            f"[tail][head]amix=inputs=2:normalize=0[xf];"
            f"[body][xf]concat=n=2:v=0:a=1,loudnorm=I=-20:TP=-2,aresample=44100[out]"
        )
        dst = os.path.join(OUT, f"{name}.ogg")
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", raw, "-filter_complex", fc, "-map", "[out]",
                        "-c:a", "libvorbis", "-q:a", "4", dst], check=True)
        print(name, round(body, 1), "с")


if __name__ == "__main__":
    main()
