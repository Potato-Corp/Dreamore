"""Лист кадров витрины 2x3 без масштабирования: python tools/sheet.py target/shots out.png [имена...]"""
import sys
from PIL import Image
d, out = sys.argv[1], sys.argv[2]
names = sys.argv[3:] or ["01_floating_amethyst", "02_opal_closeup", "03_grass_frame", "05_crystal_row", "06_mine_corridor", "07_mine_wall_crystal"]
ims = [Image.open(f"{d}/{n}.png").convert("RGB") for n in names]
w, h = ims[0].size
cols = 3 if len(ims) > 4 else 2
s = Image.new("RGB", (w * cols, h * ((len(ims) + cols - 1) // cols)))
for i, im in enumerate(ims):
    s.paste(im, ((i % cols) * w, (i // cols) * h))
s.save(out)
