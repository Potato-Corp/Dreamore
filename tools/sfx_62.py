"""Звуки Update 6.2, этап 5: прыжок, писк хомяка, петли пчёл и ветра при падении.

Всё из записей freesound (CC0), склейка ffmpeg. python tools/sfx_62.py — заново собрать файлы
и строки в assets/sfx/SOURCES.txt.
"""
import os, subprocess, sys, tempfile, urllib.request
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(__file__))
from sfx_audition import api, retry, OUT  # noqa: E402

TMP = tempfile.mkdtemp()
MONO = "aformat=channel_layouts=mono:sample_rates=44100"


def fetch(sid):
    r = api(f"sounds/{sid}/", fields="id,name,username,previews,url,license")
    assert "publicdomain/zero" in r["license"], sid
    path = os.path.join(TMP, f"{sid}.ogg")
    retry(urllib.request.urlretrieve, r["previews"]["preview-hq-ogg"], path)
    return path, r


def render(name, inputs, graph):
    args = ["ffmpeg", "-y", "-loglevel", "error"]
    for i in inputs:
        args += ["-i", i]
    subprocess.run(args + ["-filter_complex", graph, "-map", "[out]", "-ac", "1", "-c:a", "libvorbis", "-q:a", "5",
                           os.path.join(OUT, name + ".ogg")], check=True)


def loop(i, start, length, x, label):
    """Петля: хвост `x` секунд плавно перетекает в начало, шва не слышно."""
    end = start + length + x
    return (f"[{i}:a]{MONO},asplit=3[a{i}][b{i}][c{i}];"
            f"[a{i}]atrim={start + x}:{end - x},asetpts=PTS-STARTPTS[m{i}];"
            f"[b{i}]atrim={end - x}:{end},asetpts=PTS-STARTPTS,afade=t=out:st=0:d={x}[t{i}];"
            f"[c{i}]atrim={start}:{start + x},asetpts=PTS-STARTPTS,afade=t=in:st=0:d={x}[h{i}];"
            f"[t{i}][h{i}]amix=inputs=2:normalize=0[x{i}];[m{i}][x{i}]concat=n=2:v=0:a=1[{label}];")


def main():
    ids = [559976, 512677, 435748, 496237, 675715, 817187]
    with ThreadPoolExecutor(6) as e:
        got = dict(zip(ids, e.map(fetch, ids)))
    src = {i: g[0] for i, g in got.items()}
    made = {}
    # Прыжок: тихий толчок ногой и сразу мягкий взмах, ~0,25 с; три варианта по высоте.
    for k, f in enumerate([0.88, 0.96, 1.04], 1):
        render(f"jump_{k}", [src[559976], src[512677]],
               f"[0:a]{MONO},atrim=0.30:0.52,asetpts=PTS-STARTPTS,asetrate=44100*{f},aresample=44100,lowpass=f=3800,"
               f"afade=t=in:d=0.02,afade=t=out:st=0.12:d=0.10,volume=-2dB[w];"
               f"[1:a]{MONO},atrim=0.01:0.14,asetpts=PTS-STARTPTS,asetrate=44100*{f},aresample=44100,lowpass=f=2600,"
               f"afade=t=out:st=0.04:d=0.08,volume=7dB[s];[s][w]amix=inputs=2:normalize=0:duration=longest[out]")
        made[f"jump_{k}"] = [559976, 512677]
    # Хомяк: три «уик» морской свинки, выше и короче — зверёк мельче.
    for k, (a, b, f) in enumerate([(0.08, 0.30, 1.45), (0.46, 0.68, 1.6), (0.83, 1.06, 1.5)], 1):
        d = (b - a) / f
        render(f"hamster_{k}", [src[435748]],
               f"[0:a]{MONO},atrim={a}:{b},asetpts=PTS-STARTPTS,asetrate=44100*{f},aresample=44100,highpass=f=500,"
               f"afade=t=in:d=0.006,afade=t=out:st={d - 0.03}:d=0.03[out]")
        made[f"hamster_{k}"] = [435748]
    render("bees_1", [src[496237]], loop(0, 0.2, 4.8, 0.35, "l") + "[l]highpass=f=90,lowpass=f=5000[out]")
    made["bees_1"] = [496237]
    # Ветер при падении: свист поверх шума потока.
    render("fall_wind_1", [src[675715], src[817187]],
           loop(0, 1.0, 16.0, 2.0, "p") + loop(1, 4.0, 16.0, 2.0, "q")
           + "[p]volume=-3dB[p1];[q]highpass=f=180,volume=0dB[q1];[p1][q1]amix=inputs=2:normalize=0[out]")
    made["fall_wind_1"] = [675715, 817187]
    level(made)
    path = os.path.join(OUT, "SOURCES.txt")
    old = open(path, encoding="utf-8").read().splitlines()
    gone = ("jump_", "bee_buzz_", "hamster_", "bees_", "fall_wind_")
    new = [f"{n}.ogg\t" + " + ".join(got[i][1]["name"] for i in s) + "\t" + " + ".join(got[i][1]["username"] for i in s)
           + "\t" + " ".join(got[i][1]["url"] for i in s) + "\tCC0" for n, s in made.items()]
    open(path, "w", encoding="utf-8").write("\n".join(sorted([l for l in old if l and not l.startswith(gone)] + new)) + "\n")


def level(names):
    """Пик каждого файла — −2 дБ: громкость задаёт `SfxId::spec`."""
    for n in names:
        p = os.path.join(OUT, n + ".ogg")
        out = subprocess.run(["ffmpeg", "-hide_banner", "-i", p, "-af", "volumedetect", "-f", "null", "-"], capture_output=True, text=True).stderr
        peak = float(out.split("max_volume:")[1].split("dB")[0])
        mean = float(out.split("mean_volume:")[1].split("dB")[0])
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", p, "-af", f"volume={-2 - peak}dB", "-c:a", "libvorbis", "-q:a", "5", p + ".tmp.ogg"], check=True)
        os.replace(p + ".tmp.ogg", p)
        print(n, "пик", peak, "среднее после", round(mean - 2 - peak, 1))


if __name__ == "__main__":
    main()
