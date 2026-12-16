"""Кандидаты звуков для прослушивания: freesound.org, только CC0 → builds/sfx_audition/index.html.

Каждый кандидат уже обработан так же, как попадёт в игру (tools/sfx_fetch.py::process): моно,
обрезка тишины, предел длины, затухание, громкость. На странице отметить подходящие и нажать
«Сохранить выбор» — в Загрузки ляжет dreamore_sfx_choice.json, его читает `--install`.

python tools/sfx_audition.py            собрать страницу (все звуки)
python tools/sfx_audition.py jump land  только эти
python tools/sfx_audition.py --install  поставить выбранное в assets/sfx и SOURCES.txt
"""
import html, json, os, shutil, subprocess, sys, tempfile, urllib.request

sys.path.insert(0, os.path.dirname(__file__))
from sfx_fetch import api as _api, process, OUT  # noqa: E402
import time


def retry(f, *a, **k):
    for n in range(5):
        try:
            return f(*a, **k)
        except OSError as e:
            print("  сеть:", e, "повтор")
            time.sleep(2 + 3 * n)
    return f(*a, **k)


def api(*a, **k):
    return retry(_api, *a, **k)

ROOT = os.path.join(os.path.dirname(__file__), "..")
DIR = os.path.join(ROOT, "builds", "sfx_audition")
CHOICE = os.path.join(os.path.expanduser("~"), "Downloads", "dreamore_sfx_choice.json")

# имя: (подпись, запросы, мин. и макс. длина исходника, обрезать до, сек)
WANT = {
    "pick_rock": ("Удар киркой по камню", ["pickaxe", "mining", "stone hit", "rock hit", "chisel", "hammer stone", "rock impact"], 0.1, 20.0, 0.6),
    "pick_wood": ("Удар топором по дереву", ["axe chop wood", "axe impact wood", "chopping wood single hit"], 0.1, 2.5, 0.5),
    "pick_dirt": ("Копание земли и песка", ["shovel dirt dig", "spade dig soil", "digging sand"], 0.1, 2.5, 0.5),
    "grass": ("Кошение травы, куст", ["grass swish", "foliage rustle", "bush rustle short", "scythe grass"], 0.2, 3.0, 0.5),
    "jump": ("Прыжок", ["jump effort male", "jump grunt", "jump cloth whoosh"], 0.1, 1.5, 0.4),
    "land": ("Приземление", ["landing dirt footstep", "jump landing ground", "footstep gravel land"], 0.1, 1.5, 0.4),
    "pickup": ("Подбор предмета", ["item pickup soft", "pickup pop", "collect item", "inventory pick up"], 0.05, 1.0, 0.4),
    "hurt": ("Получение урона", ["male pain grunt short", "hurt male", "pain oof"], 0.1, 1.5, 0.6),
    "fall": ("Удар о землю при падении", ["body fall ground", "body thud dirt", "bodyfall"], 0.2, 2.0, 0.8),
    "hunger": ("Голод (урчание живота)", ["stomach growl", "stomach rumble"], 0.4, 4.0, 1.4),
    "gasp": ("Мало кислорода (пузыри)", ["underwater bubbles", "air bubbles water", "bubbles escape"], 0.3, 3.0, 0.8),
    "splash": ("Прыжок в воду с высоты", ["body splash water", "big water splash", "jump into water"], 0.4, 3.0, 1.2),
    "splash_small": ("Вход в воду, малый всплеск", ["small splash", "object drop water", "pebble water plop"], 0.1, 1.5, 0.6),
    "crystal_land": ("НОВЫЙ: кристалл падает на пол", ["glass tink", "small glass drop", "quartz", "gem drop", "pebble drop", "glass clink", "crystal hit"], 0.05, 2.0, 0.7),
}
PER = 8
MORE = {"pick_rock": 12, "crystal_land": 12}
# Те, что уже стояли в игре (все, кроме найденных сейчас, пользователю не понравились).
OLD = {417994, 504626, 96125, 96126, 478653, 327894, 396016, 396013, 52293, 447911, 547209, 257709, 257710,
       364690, 345437, 464488, 172960, 207824, 651292, 651293, 213005, 760567, 760566, 760565, 452554, 421929,
       536736, 665183, 523649, 824189, 9508, 442773, 398032, 319418, 431670, 431019, 638696, 233629, 233633}
SKIP = ("laser", "shot", "gun", "coin", "scream", "music", "loop", "ambience", "voice over", "female", "button", "_ui_", " ui ", "rumble", "tumble", "push", "dish", "robot", "bonk", "throwing", "beer", "cheers", "metronome")


def candidates(queries, lo, hi, skip=SKIP):
    seen, out = set(), []
    for sort in ("rating_desc", "downloads_desc"):
        for q in queries:
            flt = f'license:"Creative Commons 0" duration:[{lo} TO {hi}]'
            if sort == "rating_desc":
                flt += " num_ratings:[3 TO *]"
            res = api("search/", query=q, filter=flt, sort=sort, page_size=6,
                      fields="id,name,username,duration,previews,url,avg_rating,num_downloads")
            for r in res.get("results", []):
                if r["id"] in seen or r["id"] in OLD or any(w in r["name"].lower() for w in skip):
                    continue
                seen.add(r["id"])
                out.append(r)
    # Сначала оценённые повыше, потом популярные.
    out.sort(key=lambda r: (-(r.get("avg_rating") or 0) * 1000 - min(r.get("num_downloads") or 0, 999)))
    return out


def build(only):
    os.makedirs(DIR, exist_ok=True)
    meta_path = os.path.join(DIR, "meta.json")
    meta = json.load(open(meta_path, encoding="utf-8")) if os.path.exists(meta_path) else {}
    tmp = tempfile.mkdtemp()
    for name, (title, queries, lo, hi, cut) in WANT.items():
        if only and name not in only:
            continue
        rows = []
        for s in candidates(queries, lo, hi)[:MORE.get(name, PER)]:
            raw = os.path.join(tmp, f"{s['id']}.ogg")
            retry(urllib.request.urlretrieve, s["previews"]["preview-hq-ogg"], raw)
            fn = f"{name}__{s['id']}.ogg"
            try:
                process(raw, os.path.join(DIR, fn), cut)
            except Exception as e:  # битый файл — пропустить
                print("  skip", s["id"], e)
                continue
            rows.append({"file": fn, "id": s["id"], "name": s["name"], "user": s["username"], "url": s["url"],
                         "rating": round(s.get("avg_rating") or 0, 1), "downloads": s.get("num_downloads") or 0})
        old = [f"old/{f}" for f in sorted(os.listdir(OUT)) if f.startswith(name + "_") and f[len(name) + 1:-4].isdigit()]
        meta[name] = {"title": title, "rows": rows, "old": old}
        print(name, len(rows))
    os.makedirs(os.path.join(DIR, "old"), exist_ok=True)
    for f in os.listdir(OUT):
        if f.endswith(".ogg"):
            shutil.copy(os.path.join(OUT, f), os.path.join(DIR, "old", f))
    json.dump(meta, open(meta_path, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    page(meta)


def page(meta, show=None):
    parts = []
    for name, m in meta.items():
        if show and name not in show:
            continue
        olds = "".join(f'<label class=o><input type="checkbox" data-n="{name}" data-f="{o}"> <audio controls preload="none" src="{o}"></audio></label>'
                       for o in m["old"]) or "<i>нет</i>"
        rows = "".join(
            f'<tr><td><label><input type="checkbox" data-n="{name}" data-f="{r["file"]}"></label></td>'
            f'<td><audio controls preload="none" src="{r["file"]}"></audio></td>'
            f'<td>{html.escape(r["name"])}<br><small>{html.escape(r["user"])} · ★{r["rating"]} · {r["downloads"]} скач.</small></td></tr>'
            for r in m["rows"])
        parts.append(f'<section><h2>{html.escape(m["title"])} <small>({name})</small></h2>'
                     f'<p class=old>Сейчас в игре (их тоже можно отметить):<br>{olds}</p>'
                     f'<table>{rows}</table>'
                     f'<p><label><input type="checkbox" data-n="{name}" data-f="__keep__"> оставить как сейчас</label> '
                     f'<label><input type="checkbox" data-n="{name}" data-f="__none__"> ничего не подходит</label></p></section>')
    doc = f"""<!DOCTYPE html><html lang=ru><meta charset=utf-8><title>Dreamore — выбор звуков</title>
<style>body{{font:15px system-ui;background:#1c1a24;color:#eee;max-width:900px;margin:auto;padding:20px}}
section{{background:#29263a;border-radius:10px;padding:10px 16px;margin:14px 0}}h2{{margin:6px 0;color:#ffb35c}}
small{{color:#aaa}}td{{padding:3px 8px}}audio{{height:32px;vertical-align:middle}}.old audio{{width:200px}}.o{{display:inline-block;margin:3px 14px 3px 0}}
input{{transform:scale(1.4)}}body{{padding-left:90px}}#save{{position:fixed;left:0;top:0;bottom:0;width:70px;background:#ff8a3d;border:0;cursor:pointer;font-size:17px;font-weight:600;writing-mode:vertical-rl;transform:rotate(180deg)}}#save:hover{{background:#ffa060}}</style>
<h1>Dreamore — звуки</h1>
<p>Отметь все варианты, которые подходят (лучше 2–3 на звук: в игре они чередуются). Если ничего не подходит — так и отметь, поищу ещё или поищешь сам.</p>
<button id=save>Сохранить выбор</button>
{''.join(parts)}
<script>
document.getElementById('save').onclick=()=>{{const c={{}};
document.querySelectorAll('input:checked').forEach(i=>(c[i.dataset.n]??=[]).push(i.dataset.f));
const a=document.createElement('a');a.href=URL.createObjectURL(new Blob([JSON.stringify(c,null,1)],{{type:'application/json'}}));
a.download='dreamore_sfx_choice.json';a.click();}};
</script></html>"""
    open(os.path.join(DIR, "index.html"), "w", encoding="utf-8").write(doc)


def install():
    meta = json.load(open(os.path.join(DIR, "meta.json"), encoding="utf-8"))
    choice = json.load(open(CHOICE, encoding="utf-8"))
    src_path = os.path.join(OUT, "SOURCES.txt")
    sources = open(src_path, encoding="utf-8").read().splitlines()
    for name, files in choice.items():
        files = [f for f in files if not f.startswith("__")]
        if not files:
            print(name, "без изменений")
            continue
        for f in os.listdir(OUT):
            if f.startswith(name + "_") and f[len(name) + 1:-4].isdigit():
                os.remove(os.path.join(OUT, f))
        old_src = {l.split("\t")[0]: l.split("\t", 1)[1] for l in sources if "\t" in l}
        sources = [l for l in sources if not (l.startswith(name + "_") and l.split("\t")[0][len(name) + 1:-4].isdigit())]
        rows = {r["file"]: r for r in meta[name]["rows"]}
        for k, f in enumerate(files, 1):
            # «old/…» — звук, который уже стоял в игре (копия в builds/sfx_audition/old).
            shutil.copy(os.path.join(DIR, f), os.path.join(OUT, f"{name}_{k}.ogg"))
            if f.startswith("old/"):
                sources.append(f"{name}_{k}.ogg\t{old_src[f[4:]]}")
            else:
                r = rows[f]
                sources.append(f"{name}_{k}.ogg\t{r['name']}\t{r['user']}\t{r['url']}\tCC0")
        print(name, len(files))
    open(src_path, "w", encoding="utf-8").write("\n".join(sorted(sources)) + "\n")


ROUND2 = ["hurt", "crystal_light", "crystal_medium", "crystal_heavy"]

# Новые звуки (просьба 2026-12-09): имя: (подпись, запросы, мин./макс. длина, обрезать до, лишние слова, можно петли и фон)
NEW = {
    "cave_in": ("Обвал в шахте", ["cave in", "rock collapse", "rockfall", "rubble fall", "debris collapse"], 1.0, 15.0, 3.0, ("building", "glass"), True),
    "leaves": ("Вход в листву дерева", ["leaves rustle", "bush rustle", "foliage movement", "walking through bushes", "branches leaves"], 0.3, 6.0, 0.9, ("paper", "plastic"), False),
    "fish_cast": ("Рыбалка: заброс удочки", ["fishing cast", "fishing rod whoosh", "rod cast", "whip swish"], 0.2, 4.0, 1.0, (), False),
    "fish_reel": ("Рыбалка: катушка", ["fishing reel", "reel spinning", "ratchet reel"], 0.5, 8.0, 1.5, (), True),
    "fish_bite": ("Рыбалка: поклёвка (бульк поплавка)", ["bobber water", "plop water", "fish bite water", "small plop"], 0.1, 2.0, 0.6, (), False),
    "lift": ("Лифт: едет", ["elevator motor", "winch", "mine elevator", "freight elevator", "cable lift"], 1.0, 20.0, 3.0, ("ding", "voice", "music"), True),
    "lift_stop": ("Лифт: остановка, лязг", ["elevator stop", "metal clank", "cage door metal", "chain clank"], 0.2, 3.0, 1.2, (), False),
    "ram_thud": ("Рыба-таран бьёт в стену", ["underwater thud", "heavy thud", "boom impact", "big impact wall", "body hit wall"], 0.2, 4.0, 1.5, ("gun", "explosion"), False),
    "ledge_fall": ("Падение выступа (кусок скалы)", ["rock fall", "boulder drop", "rock break fall", "stone crumble"], 0.4, 6.0, 2.0, ("water",), False),
    "waves": ("Волны на берегу (фон)", ["waves shore", "gentle waves beach", "lake shore waves", "ocean waves"], 4.0, 120.0, 8.0, ("storm", "music"), True),
    "birds": ("Крик птиц", ["bird call", "seagull", "bird chirp", "crow caw", "forest bird"], 0.3, 8.0, 2.5, ("music",), True),
}


def pitched(src, dst, factor):
    """Тот же звук выше (factor > 1) или ниже: меняется и длина, как у настоящего предмета другого размера."""
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", src, "-af",
                    f"asetrate=44100*{factor},aresample=44100", "-c:a", "libvorbis", "-q:a", "5", dst], check=True)


def search_rows(name, queries, lo, hi, cut, count, skip=(), base=SKIP):
    tmp = tempfile.mkdtemp()
    rows = []
    for s in candidates(queries, lo, hi, base):
        if len(rows) >= count:
            break
        if any(w in s["name"].lower() for w in skip):
            continue
        raw = os.path.join(tmp, f"{s['id']}.ogg")
        retry(urllib.request.urlretrieve, s["previews"]["preview-hq-ogg"], raw)
        fn = f"{name}__{s['id']}.ogg"
        try:
            process(raw, os.path.join(DIR, fn), cut)
        except Exception as e:
            print("  skip", s["id"], e)
            continue
        rows.append({"file": fn, "id": s["id"], "name": s["name"], "user": s["username"], "url": s["url"],
                     "rating": round(s.get("avg_rating") or 0, 1), "downloads": s.get("num_downloads") or 0})
    return rows


def round2():
    """Второй круг (2026-12-09): удар вместо стона и кристаллы трёх весов."""
    meta_path = os.path.join(DIR, "meta.json")
    meta = json.load(open(meta_path, encoding="utf-8"))
    first = json.load(open(os.path.join(DIR, "choice_round1.json"), encoding="utf-8"))
    # Урон: удар, как в Minecraft, без голоса.
    voice = ("grunt", "voice", "male", "oof", "ugh", "pain", "scream", "vocal", "yell", "gasp")
    meta["hurt"] = {"title": "Получение урона: удар без голоса (как в Minecraft)", "old": [],
                    "rows": search_rows("hurt", ["punch", "body hit", "hit impact", "damage hit", "punch impact flesh", "hit sound game", "thump hit"],
                                        0.05, 1.5, 0.4, 12, voice)}
    chosen = [r for r in meta["crystal_land"]["rows"] if r["file"] in first["crystal_land"]]
    spec = {
        "crystal_light": ("Кристалл: лёгкий (маленький)", 1.35, ["glass tink", "small glass tap", "tiny bell tink", "ceramic tap"], 0.05, 1.5),
        "crystal_medium": ("Кристалл: средний", 1.0, ["gem drop", "glass clink", "crystal hit"], 0.05, 2.0),
        "crystal_heavy": ("Кристалл: тяжёлый (большой)", 0.72, ["rock drop", "stone drop floor", "heavy glass drop", "stone on stone"], 0.1, 2.0),
    }
    for name, (title, factor, queries, lo, hi) in spec.items():
        rows = []
        for r in chosen:
            if factor == 1.0:
                rows.append(dict(r, name="★ твой выбор: " + r["name"]))
            else:
                fn = f"{name}__{r['id']}_p.ogg"
                pitched(os.path.join(DIR, r["file"]), os.path.join(DIR, fn), factor)
                rows.append(dict(r, file=fn, name=("★ твой выбор, выше: " if factor > 1 else "★ твой выбор, ниже: ") + r["name"]))
        if factor != 1.0:
            rows += [dict(r, name="★ твой выбор как есть: " + r["name"]) for r in chosen]
        have = {r["id"] for r in rows}
        rows += [r for r in search_rows(name, queries, lo, hi, 0.7, 6, ("water", "splash", "broom")) if r["id"] not in have]
        meta[name] = {"title": title, "old": [], "rows": rows}
        print(name, len(rows))
    json.dump(meta, open(meta_path, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    page(meta, ROUND2)


def round2_new():
    """Новые звуки второго круга, без перекачки урона и кристаллов."""
    meta_path = os.path.join(DIR, "meta.json")
    meta = json.load(open(meta_path, encoding="utf-8"))
    for name, (title, queries, lo, hi, cut, skip, loops) in NEW.items():
        base = tuple(w for w in SKIP if w not in ("loop", "ambience")) if loops else SKIP
        meta[name] = {"title": "НОВЫЙ: " + title, "old": [], "rows": search_rows(name, queries, lo, hi, cut, 10, skip, base)}
        print(name, len(meta[name]["rows"]))
    json.dump(meta, open(meta_path, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    page(meta, ROUND2 + list(NEW))



# Третий круг (2026-12-09): остаток списка docs/SOUNDS.md и поклёвка заново.
NEW3 = {
    "drop": ("Выбросить предмет", ["throw whoosh small", "toss object", "drop item soft", "cloth drop"], 0.1, 2.0, 0.5, ("glass",), False),
    "item_splash": ("Предмет упал в воду", ["object drop water", "stone into water", "plop water", "small object splash"], 0.1, 2.5, 0.8, (), False),
    "hatch_smoke": ("Дым из люка (шипение, по кругу)", ["steam hiss", "smoke vent", "steam release", "gas hiss"], 1.0, 20.0, 3.0, ("train", "kettle whistle"), True),
    "pda_text": ("Текст в КПК (печать букв)", ["text blip", "typewriter beep", "dialogue blip", "ui type", "computer beep short"], 0.02, 1.0, 0.15, (), False),
    "fish_bite": ("Поклёвка (ещё раз)", ["bobber plop", "fishing bite", "water bloop", "drip plop", "bubble pop water"], 0.05, 1.5, 0.5, (), False),
}


def round3():
    meta_path = os.path.join(DIR, "meta.json")
    meta = json.load(open(meta_path, encoding="utf-8"))
    used = {r["id"] for r in meta.get("fish_bite", {}).get("rows", [])}
    for name, (title, queries, lo, hi, cut, skip, loops) in NEW3.items():
        base = tuple(w for w in SKIP if w not in ("loop", "ambience")) if loops else SKIP
        rows = [r for r in search_rows(name, queries, lo, hi, cut, 12, skip, base) if r["id"] not in used]
        meta[name] = {"title": "НОВЫЙ: " + title, "old": [], "rows": rows}
        print(name, len(rows))
    json.dump(meta, open(meta_path, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    page(meta, list(NEW3))


# Четвёртый круг (Update 5, группа D, 2026-12-16): «звуки Кевина, сундука и т. д. ужасны» и новые звуки.
NEW4 = {
    "kevin_burrow": ("Кевин зарывается в песок", ["sand slide", "digging sand fast", "sand pouring heavy", "gravel slide", "burrowing earth", "sand whoosh"], 0.5, 12.0, 2.0, ("glass",), True),
    "chest_open": ("Открыть сундук", ["wooden chest open", "treasure chest", "wooden box open", "old wooden lid", "chest latch"], 0.2, 5.0, 1.1, ("drawer plastic",), False),
    "craft": ("Крафт на верстаке", ["hammer wood", "wood tap", "woodworking hammer", "wood knock", "craft item"], 0.05, 4.0, 0.5, ("door",), False),
    "door_open": ("Открыть дверь", ["wooden door open", "door creak open short", "cabin door open", "old door open"], 0.2, 4.0, 1.0, ("car",), False),
    "door_close": ("Закрыть дверь", ["wooden door close", "door shut wood", "cabin door close"], 0.2, 3.0, 0.8, ("car",), False),
    "trapdoor": ("Люк", ["wooden hatch", "trapdoor", "wooden lid close", "heavy wood plank drop"], 0.2, 4.0, 1.0, ("car",), False),
    "lamp_push": ("Качнулся фонарь", ["lantern", "small chain rattle", "chain swing", "metal squeak swing", "bucket handle"], 0.1, 4.0, 0.8, ("wd-40", "flashlight", "clic", "door"), False),
    "snail_squish": ("Улитка", ["squish", "slime", "wet squelch", "mud squish"], 0.05, 2.0, 0.5, (), False),
    "anvil_work": ("НОВЫЙ: работа на наковальне", ["anvil hit", "blacksmith hammer", "anvil hammer", "hammer on metal", "forge hammer"], 0.1, 8.0, 1.2, ("church", "bell"), False),
    "anvil_place": ("НОВЫЙ: поставить наковальню", ["heavy metal drop", "heavy metal thud", "anvil drop", "iron weight drop", "metal object ground"], 0.1, 4.0, 1.2, ("car",), False),
    "hay_break": ("НОВЫЙ: разобрать сено", ["hay bale", "dry grass rustle", "dry leaves rustle", "grass cut", "rustling straw", "brushing dry grass"], 0.2, 8.0, 0.9, ("drink", "slurp", "cup", "bubbl", "suck", "heyy", "salto", "golpe", "iron"), False),
    "barrel_open": ("НОВЫЙ: открыть или разбить бочку", ["wooden barrel", "barrel lid", "wooden lid open", "wood box lid", "wooden crate open", "cork barrel"], 0.1, 5.0, 1.1, ("gun", "spaceship", "knife", "piano", "destory"), False),
}


def round4(only=()):
    """Собрать страницу и поставить новым звукам первые два варианта, пока пользователь не выбрал."""
    meta_path = os.path.join(DIR, "meta.json")
    meta = json.load(open(meta_path, encoding="utf-8"))
    os.makedirs(os.path.join(DIR, "old"), exist_ok=True)
    have = sorted(f for f in os.listdir(OUT) if f.endswith(".ogg"))
    for f in have:
        shutil.copy(os.path.join(OUT, f), os.path.join(DIR, "old", f))
    for name, (title, queries, lo, hi, cut, skip, loops) in ((k, v) for k, v in NEW4.items() if not only or k in only):
        base = tuple(w for w in SKIP if w not in ("loop", "ambience")) if loops else SKIP
        old = [f"old/{f}" for f in have if f.startswith(name + "_") and f[len(name) + 1:-4].isdigit()]
        meta[name] = {"title": title, "old": old, "rows": search_rows(name, queries, lo, hi, cut, 12, skip, base)}
        print(name, len(meta[name]["rows"]), "|", "; ".join(r["name"][:34] for r in meta[name]["rows"]))
    json.dump(meta, open(meta_path, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    page(meta, list(NEW4))


if __name__ == "__main__":
    args = sys.argv[1:]
    if args[:1] == ["--round4"]:
        round4(args[1:])
        sys.exit()
    if args == ["--round3"]:
        round3()
    elif args == ["--round2"]:
        round2()
        round2_new()
    elif args == ["--round2-new"]:
        round2_new()
    elif args == ["--install"]:
        install()
    elif args == ["--page"]:
        page(json.load(open(os.path.join(DIR, "meta.json"), encoding="utf-8")))
    else:
        build(set(args))
