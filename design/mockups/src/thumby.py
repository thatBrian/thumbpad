"""Writes thumby.svg from hand-placed curves (measured off src/device-src.png).
Every outline is drawn for the left half only and mirrored, so the two sides
match exactly. Run: python3 src/thumby.py   (from design/mockups)"""
import re, pathlib

W = 512
here = pathlib.Path(__file__).resolve().parent.parent

def sym(y0, segs):
    """Closed path from a left half: starts on the centre line at y0, runs the
    cubic segments (c1, c2, end) down the left side back to the centre line,
    then the mirror image back up the right side."""
    pts = [(W / 2, y0)] + [s[2] for s in segs]
    d = [f"M{W/2:g},{y0:g}"]
    for c1, c2, p in segs:
        d.append(f"C{c1[0]:g},{c1[1]:g} {c2[0]:g},{c2[1]:g} {p[0]:g},{p[1]:g}")
    for i in range(len(segs) - 1, -1, -1):
        c1, c2, _ = segs[i]
        p = pts[i]
        d.append(f"C{W-c2[0]:g},{c2[1]:g} {W-c1[0]:g},{c1[1]:g} {W-p[0]:g},{p[1]:g}")
    return "".join(d) + "Z"

def line(a, b):  # straight segment written as a cubic
    return ((a[0] + (b[0] - a[0]) / 3, a[1] + (b[1] - a[1]) / 3),
            (a[0] + (b[0] - a[0]) * 2 / 3, a[1] + (b[1] - a[1]) * 2 / 3), b)

def mirror(d):  # flip a path left-right (x -> 512 - x)
    return re.sub(r"(-?[\d.]+),(-?[\d.]+)", lambda m: f"{W-float(m[1]):g},{m[2]}", d)

shell = sym(93, [
    line((256, 93), (142, 93)),
    ((127, 93), (119, 98), (110, 108)),        # top corner
    ((101, 118), (93, 123), (78, 126.5)),      # dip to the shoulder
    line((78, 126.5), (42, 135)),
    ((29, 138), (23, 144), (21, 157)),         # shoulder corner
    ((17, 190), (10, 242), (8, 282)),          # side
    ((6.5, 310), (6, 330), (8, 342)),
    ((10.5, 356), (20, 365.5), (36, 372)),     # lower corner
    ((60, 381.5), (80, 386), (100, 394)),
    ((122, 403), (142, 410), (176, 414.5)),
    ((202, 418), (230, 419), (256, 419)),
])
face = sym(107, [
    line((256, 107), (142, 107)),
    ((130, 107), (123, 111), (115, 120)),
    ((105, 131), (96, 135), (80, 138.5)),
    line((80, 138.5), (48, 146)),
    ((37, 148.5), (32, 153), (30, 164)),
    ((26, 195), (19, 244), (17, 283)),
    ((15.5, 310), (15, 328), (17, 339)),
    ((19, 351), (27, 359.5), (42, 365.5)),
    ((63, 374), (83, 379), (102, 387)),
    ((123, 396), (143, 404), (177, 409.5)),
    ((202, 413.5), (230, 415), (256, 415)),
])
bezel = sym(137, [
    ((220, 137), (180, 139), (156, 142)),
    ((138, 144), (131, 150), (129, 165)),
    ((125, 200), (121, 270), (121, 330)),
    ((121, 352), (125, 362), (136, 370)),
    ((149, 379.5), (208, 390), (256, 390)),
])
# shoulder button and side grip sit behind the shell; only their outer edge shows
btn_l = ("M120,102C100,106 72,110 52,115C33,120 22,131 17,146"
         "C16,149.5 17.5,151 20,151L44,151L132,112Z")
grip_l = ("M14,161C10,200 4,250 2,290C1,315 2,335 6,346"
          "C9,358 18,366.5 36,372L70,360L40,200L20,161Z")

def dpad():
    x, y, a = 38.0, 198.0, 21.7           # left, top, arm width
    cx, cy = x + 1.5 * a, y + 1.5 * a
    arm = lambda i, ax, ay, w, h: f'<rect id="btn-{i}" class="btn" x="{ax:.1f}" y="{ay:.1f}" width="{w:.1f}" height="{h:.1f}" rx="3"/>'
    return "".join([
        arm("up", x + a, y, a, a + 4), arm("down", x + a, y + 2 * a - 4, a, a + 4),
        arm("left", x, y + a, a + 4, a), arm("right", x + 2 * a - 4, y + a, a + 4, a),
        f'<rect class="btn-fixed" x="{x+a:.1f}" y="{y+a:.1f}" width="{a:.1f}" height="{a:.1f}"/>',
        f'<circle fill="#9793AA" cx="{cx:.2f}" cy="{cy:.2f}" r="7.8"/>'])

speaker = "".join(
    f'<line x1="460.7" y1="{291.3+i*9.35:.1f}" x2="404.1" y2="{306.8+i*9.35:.1f}" stroke="#342B60" stroke-width="4.6" stroke-linecap="round"/>'
    for i in range(5))

body = f'''  <path id="grip" fill="#CCCCCC" d="{grip_l} {mirror(grip_l)}"/>
  <path id="btn-l" class="shoulder" fill="#CCCCCC" d="{btn_l}"/>
  <path id="btn-r" class="shoulder" fill="#CCCCCC" d="{mirror(btn_l)}"/>
  <path id="shell" fill="#6A5DA2" d="{shell}"/>
  <path id="shell-face" fill="#544587" d="{face}"/>
  <path id="bezel" fill="#1A1A1A" d="{bezel}"/>
  <rect id="screen-frame" x="140" y="163" width="231" height="164" fill="#000000"/>
  <rect id="screen" x="144" y="167" width="223" height="156" fill="#333333"/>
  <g id="dpad">{dpad()}</g>
  <circle id="btn-b" class="btn" cx="410.5" cy="226.5" r="18"/>
  <circle id="btn-a" class="btn" cx="461.5" cy="210" r="18"/>
  <g id="btn-menu-group"><line x1="45.5" y1="309.2" x2="89" y2="320.8" stroke="#342B60" stroke-width="18.6" stroke-linecap="round"/><circle id="btn-menu" class="btn" cx="89" cy="321" r="6.5"/></g>
  <g id="speaker">{speaker}</g>'''

svg = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {W}" width="{W}" height="{W}">
  <style>
    .btn {{ fill: #C0BAD4; }} .btn-fixed {{ fill: #C0BAD4; }}
    .btn.on {{ fill: #0A7AFF; }} .shoulder.on {{ fill: #0A7AFF; }}
  </style>
{body}
</svg>
'''
(here / "thumby.svg").write_text(svg)
print(len(svg), "bytes")
