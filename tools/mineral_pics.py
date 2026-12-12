"""Картинки минералов для сайта (scripts/mineral_pics.ps1).

poses — строки «id x,y,z,yaw,pitch» для каждого минерала (раскладка как testworld::mineral_spot);
crop  — вырезает самородок из снимков shots/minerals/<id>.png в wiki/img/minerals/<id>.png.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PLATFORM_Y = 18.0


def spot(i):
    row, col = i // 26, i % 26
    return (-28.0 + col * 2.2, PLATFORM_Y + 0.2, 24.0 + row * 3.0)


def ids():
    with open(os.path.join(ROOT, "wiki", "data", "minerals.json"), encoding="utf-8") as f:
        return [m["id"] for m in json.load(f)["minerals"]]


def poses():
    for i, mid in enumerate(ids()):
        x, y, z = spot(i)
        print(f"{mid} {x:.2f},{PLATFORM_Y + 0.62:.2f},{z + 0.55:.2f},0,-42")


def crop():
    from PIL import Image

    out = os.path.join(ROOT, "wiki", "img", "minerals")
    os.makedirs(out, exist_ok=True)
    index = {}
    for mid in ids():
        src = os.path.join(ROOT, "shots", "m_" + mid + ".png")
        if not os.path.exists(src):
            continue
        im = Image.open(src).convert("RGB")
        w, h = im.size
        # Самородок в середине кадра чуть ниже центра; справа — рука, её не берём.
        s = int(h * 0.44)
        cx, cy = w // 2, int(h * 0.57)
        box = (cx - s // 2, cy - s // 2, cx + s // 2, cy + s // 2)
        im.crop(box).resize((192, 192), Image.NEAREST).save(os.path.join(out, mid + ".png"))
        index[mid] = mid + ".png"
    with open(os.path.join(out, "index.json"), "w", encoding="utf-8") as f:
        json.dump(index, f, ensure_ascii=False, indent=0)
    print(f"картинок: {len(index)}")


if __name__ == "__main__":
    {"poses": poses, "crop": crop}[sys.argv[1]]()
