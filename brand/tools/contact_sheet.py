"""Contact sheet of every SVG in a folder at 240/64/32/16 px: python contact_sheet.py DIR OUT.png"""
import sys, subprocess, glob, os
from PIL import Image, ImageDraw
files = sorted(glob.glob(sys.argv[1] + "/*.svg")); out = sys.argv[2]
tmp = os.path.dirname(out)
W = 300; sheet = Image.new("RGB", (W * len(files), 340), "white"); d = ImageDraw.Draw(sheet)
for i, f in enumerate(files):
    for size, pos in [(240, (30, 10)), (32, (30, 270)), (16, (80, 278)), (64, (120, 262))]:
        p = f"{tmp}/_r.png"; subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), f, "-o", p], check=True)
        sheet.paste(Image.open(p).convert("RGB"), (i * W + pos[0], pos[1]))
    d.text((i * W + 30, 330 - 4), os.path.basename(f)[:-4], fill="black")
sheet.save(out)
