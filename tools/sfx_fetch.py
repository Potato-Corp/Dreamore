"""Звуки с freesound.org (только CC0) → assets/sfx/<имя>_<n>.ogg.

Ключ API читается из %USERPROFILE%\\freesound_key.txt и никуда не печатается.
Скачиваются превью (ogg высокого качества): для них вход не нужен.
Обработка ffmpeg: моно, обрезка тишины в начале, предел длины, затухание, громкость.
Что откуда взято — assets/sfx/SOURCES.txt. Чего не нашлось, остаётся от tools/sfx_gen.py.
Запуск: python tools/sfx_fetch.py [имя ...]
"""
import json, os, subprocess, sys, tempfile, urllib.parse, urllib.request

OUT = os.path.join(os.path.dirname(__file__), "..", "assets", "sfx")
KEY = open(os.path.join(os.path.expanduser("~"), "freesound_key.txt")).read().strip()

# имя: (запросы, сколько вариантов, мин. и макс. длина исходника, обрезать до, сек)
WANT = {
    "pick_rock": (["pickaxe mining", "mining pick rock", "pickaxe hit rock", "pick axe stone"], 3, 0.1, 2.0, 0.6),
    "pick_wood": (["axe chop wood", "wood chop"], 3, 0.1, 2.0, 0.5),
    "pick_dirt": (["shovel dig", "dig dirt"], 3, 0.1, 2.5, 0.5),
    "grass": (["rustling grass", "bush cut", "grass rustle"], 3, 0.2, 3.0, 0.5),
    "jump": (["jumping human", "jump effort", "cloth rustle"], 3, 0.1, 1.5, 0.4),
    "land": (["landing footstep dirt", "jump land"], 3, 0.1, 1.5, 0.4),
    "pickup": (["pickup pop", "item pickup"], 3, 0.05, 1.0, 0.4),
    "hurt": (["male grunt pain", "hurt grunt"], 3, 0.1, 1.5, 0.6),
    "fall": (["body fall", "body hit ground"], 2, 0.2, 2.0, 0.8),
    "hunger": (["stomach growl"], 2, 0.4, 4.0, 1.4),
    "gasp": (["underwater bubbles", "bubbles water"], 3, 0.3, 3.0, 0.8),
    "splash": (["water splash", "splash"], 3, 0.4, 3.0, 1.2),
    "splash_small": (["small splash", "water drop splash"], 3, 0.1, 1.5, 0.6),
    # Правки 2026-12-11b, этап E.
    "record_start": (["vinyl needle drop", "record player start", "turntable needle"], 2, 0.5, 8.0, 1.6),
    "door_open": (["wooden door open creak", "door open wood"], 2, 0.3, 3.0, 1.0),
    "door_close": (["wooden door close", "door close wood"], 2, 0.2, 3.0, 0.8),
    "trapdoor": (["wooden hatch", "trapdoor", "hatch open"], 2, 0.2, 3.0, 0.9),
    "kevin_burrow": (["digging sand", "sand avalanche", "earth rumble dig"], 2, 0.6, 5.0, 1.8),
    # Правки 2026-12-12: пчёлы.
    "bee_buzz": (["bee buzzing close", "single bee flying", "bee buzz"], 2, 0.8, 10.0, 1.8),
    "bee_sting": (["insect sting", "bee sting", "needle prick"], 2, 0.05, 2.0, 0.35),
    # Правки 2026-12-12c, этап E.
    "chest_open": (["wooden chest open", "wooden box lid open", "chest open creak"], 2, 0.3, 4.0, 1.0),
    "craft": (["hammer on wood", "hammering wood", "hammer nail wood"], 3, 0.1, 4.0, 0.45),
    "lamp_push": (["lantern rattle", "metal lantern swing", "small chain rattle"], 2, 0.2, 4.0, 0.8),
    "snail_squish": (["squish", "slime splat", "wet squelch"], 2, 0.1, 2.0, 0.45),
    # Правки 2026-12-17: взмах инструмента.
    "swing": (["swing whoosh", "sword whoosh", "stick whoosh"], 4, 0.1, 1.2, 0.4),
    # Правки 2026-12-19: блоки из минералов, удар в креативе, шаг по меторию.
    "gem_place": (["glass clink small", "crystal clink", "glass tap"], 3, 0.1, 2.0, 0.6),
    "gem_break": (["glass shatter small", "crystal break", "ice crack break"], 3, 0.2, 3.0, 0.9),
    "creative_break": (["soft pop", "bubble pop", "pop short"], 2, 0.03, 1.0, 0.3),
    "meteor_step": (["footstep concrete", "footstep stone", "footstep boot", "single footstep"], 4, 0.08, 1.5, 0.35),
    "trapdoor": (["wooden trapdoor open", "cellar door open", "wooden hatch creak"], 2, 0.3, 4.0, 1.0),
}


def api(path, **params):
    params["token"] = KEY
    url = "https://freesound.org/apiv2/" + path + "?" + urllib.parse.urlencode(params)
    with urllib.request.urlopen(url, timeout=30) as r:
        return json.load(r)


# Явные промахи поиска по названию.
SKIP = ("bell", "gong", "drum", "laser", "shot", "coin", "fear", "scream", "landing")
# Звуки, которые уже были и не понравились (кирка до 2026-12-05).
SKIP_IDS = {431019, 638696, 233629, 233633,
            # Люк до 2026-12-12c: не понравился.
            202106, 264061}


def search(query, lo, hi):
    res = api(
        "search/",
        query=query,
        filter=f'license:"Creative Commons 0" duration:[{lo} TO {hi}]',
        sort="downloads_desc",
        fields="id,name,username,duration,previews,url",
        page_size=15,
    )
    return [r for r in res.get("results", []) if r["id"] not in SKIP_IDS and not any(w in r["name"].lower() for w in SKIP)]


# Выбранные вручную записи (id на freesound), вместо поиска: правки 2026-12-12c.
PICK = {
    "craft": [494476, 540139, 173941],
    "lamp_push": [368995, 593458],
    "trapdoor": [422434, 214870],
}


def process(src, dst, cut):
    af = (
        "silenceremove=start_periods=1:start_threshold=-45dB,"
        f"atrim=0:{cut},afade=t=out:st={max(0.0, cut - 0.08)}:d=0.08,"
        "loudnorm=I=-16:TP=-1.5,aresample=44100"
    )
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", src, "-ac", "1", "-af", af,
                    "-c:a", "libvorbis", "-q:a", "5", dst], check=True)


def main():
    only = set(sys.argv[1:])
    log = []
    tmp = tempfile.mkdtemp()
    for name, (queries, count, lo, hi, cut) in WANT.items():
        if only and name not in only:
            continue
        seen, picked = set(), []
        for sid in PICK.get(name, []):
            r = api(f"sounds/{sid}/", fields="id,name,username,duration,previews,url,license")
            if "creativecommons.org/publicdomain/zero" in r.get("license", "") and len(picked) < count:
                seen.add(sid)
                picked.append(r)
        for q in queries:
            for s in search(q, lo, hi):
                if s["id"] not in seen and len(picked) < count:
                    seen.add(s["id"])
                    picked.append(s)
        for k, s in enumerate(picked, 1):
            raw = os.path.join(tmp, f"{s['id']}.ogg")
            urllib.request.urlretrieve(s["previews"]["preview-hq-ogg"], raw)
            process(raw, os.path.join(OUT, f"{name}_{k}.ogg"), cut)
            # Тихое начало тоже срезаем: иначе звук кажется запоздалым (tools/sfx_trim.py).
            import sfx_trim
            sfx_trim.trim(os.path.join(OUT, f"{name}_{k}.ogg"))
            log.append(f"{name}_{k}.ogg\t{s['name']}\t{s['username']}\t{s['url']}\tCC0")
        print(name, len(picked), "/", count, "|", "; ".join(s["name"] for s in picked))
    if log:
        path = os.path.join(OUT, "SOURCES.txt")
        old = [l for l in open(path, encoding="utf-8").read().splitlines()] if os.path.exists(path) else []
        names = {l.split("\t")[0] for l in log}
        keep = [l for l in old if l.split("\t")[0] not in names]
        open(path, "w", encoding="utf-8").write("\n".join(sorted(keep + log)) + "\n")


if __name__ == "__main__":
    main()
