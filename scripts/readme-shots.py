"""Crop, round and assemble raw screenshots into docs/ (see readme-shots.sh)."""
import pathlib, sys
from PIL import Image, ImageDraw

src, out = map(pathlib.Path, sys.argv[1:3])
out.mkdir(exist_ok=True)
EDGE = 16  # the test harness leaves 8 points around the window, at 2x


def window(path, width):
    im = Image.open(path).convert("RGB")
    im = im.crop((EDGE, EDGE, im.width - EDGE, im.height - EDGE))
    return im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)


def rounded(im, r, line=(200, 200, 198)):
    """Rounded corners and a hairline, so it reads as a window on any page."""
    k = 4
    mask = Image.new("L", (im.width * k, im.height * k), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, mask.width - 1, mask.height - 1), r * k, fill=255)
    res = im.convert("RGBA")
    ImageDraw.Draw(res).rounded_rectangle((0, 0, im.width - 1, im.height - 1), r, outline=line, width=2)
    res.putalpha(mask.resize(im.size, Image.LANCZOS))
    return res


for name in ["preview", "gamepad", "macros"]:
    rounded(window(src / "studio" / f"{name}.png", 1770), 20).save(out / f"{name}.png", optimize=True)

frames = [window(p, 900) for p in sorted((src / "studio").glob("slide-*.png"))]
there = [(frames[0], 1400)] + [(f, 40) for f in frames[1:-1]] + [(frames[-1], 1800)]
back = [(f, 40) for f in frames[-2:0:-1]]
seq = there + back
# One palette for every frame: first and last, plus blocks of the small accent
# colours, which would otherwise be too rare to survive.
both = Image.new("RGB", (900, frames[0].height * 2 + 60))
both.paste(frames[0], (0, 0))
both.paste(frames[-1], (0, frames[0].height))
for i, c in enumerate(["#0A7AFF", "#28B840", "#3DD6B5", "#85BCFB", "#93DB9F"]):
    both.paste(c, (i * 180, frames[0].height * 2, (i + 1) * 180, both.height))
pal = both.quantize(255, dither=Image.Dither.NONE)
ims = [f.quantize(palette=pal, dither=Image.Dither.NONE) for f, _ in seq]
ims[0].save(out / "slide.gif", save_all=True, append_images=ims[1:], duration=[d for _, d in seq], loop=0, optimize=True)

# The Thumby's own screens, side by side.
names = ["01-mode-gamepad", "04-gamepad-pressed", "13-folders", "08-macros-sent"]
gap, s = 24, 384
strip = Image.new("RGBA", (len(names) * s + (len(names) - 1) * gap, s), (0, 0, 0, 0))
for i, n in enumerate(names):
    im = Image.open(src / "device" / f"{n}@1x.png").convert("RGB").resize((s, s), Image.NEAREST)
    strip.paste(rounded(im, 16, (40, 44, 58)), (i * (s + gap), 0))
strip.save(out / "device-screens.png", optimize=True)
for p in sorted(out.iterdir()):
    print(p, p.stat().st_size // 1024, "KB")
