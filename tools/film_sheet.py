"""Раскадровка из кадров scripts/film.ps1: python tools/film_sheet.py shots/film_X [от] [до] [шаг] → shots/film_X.png"""
import sys, os, re
from PIL import Image, ImageDraw

d = sys.argv[1]
lo = int(sys.argv[2]) if len(sys.argv) > 2 else 0
hi = int(sys.argv[3]) if len(sys.argv) > 3 else 10**9
step = int(sys.argv[4]) if len(sys.argv) > 4 else 1
files = sorted(f for f in os.listdir(d) if f.endswith(".png"))
files = [f for f in files if lo <= int(re.match(r"f(\d+)", f).group(1)) <= hi][::step][:48]
W, H, C = 256, 144, 8
rows = (len(files) + C - 1) // C
sheet = Image.new("RGB", (C * W, rows * (H + 14)), (60, 0, 60))
dr = ImageDraw.Draw(sheet)
for i, f in enumerate(files):
    im = Image.open(os.path.join(d, f)).convert("RGB").resize((W, H))
    x, y = i % C * W, i // C * (H + 14)
    sheet.paste(im, (x, y + 14))
    dr.text((x + 2, y + 1), f[:-4], fill=(255, 255, 0))
out = d.rstrip("/\\") + ".png"
sheet.save(out)
print(out, len(files))
