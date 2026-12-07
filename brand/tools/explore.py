"""Generate logo concept explorations (brand/explorations/*.svg) on a 120-unit canvas."""
import math, os, subprocess, sys
OUT = os.path.join(os.path.dirname(__file__), "..", "explorations")
INK, PAPER, ACC = "#111214", "#FAF8F5", "#FF5B2E"

def arch(cx, cy, R, r):  # half annulus, open at bottom, sitting on y=cy
    return (f"M{cx-R},{cy} A{R},{R} 0 0 1 {cx+R},{cy} L{cx+r},{cy} "
            f"A{r},{r} 0 0 0 {cx-r},{cy} Z")
def disc(cx, cy, r):
    return f"M{cx-r},{cy} a{r},{r} 0 1 0 {2*r},0 a{r},{r} 0 1 0 {-2*r},0 Z"
def rect(x, y, w, h):
    return f"M{x},{y} h{w} v{h} h{-w} Z"
def qdisc(cx, cy, r, quad):  # quarter disc, corner at (cx,cy); quad: tr/tl/br/bl rounded side
    sx = 1 if 'r' in quad else -1; sy = -1 if 't' in quad else 1
    return (f"M{cx},{cy} L{cx},{cy+sy*r} A{r},{r} 0 0 {1 if sx*sy<0 else 0} {cx+sx*r},{cy} Z")

def svg(paths, bg=PAPER):
    body = "".join(f'<path d="{d}" fill="{c}"/>' for d, c in paths)
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120" width="120" height="120">'
            f'<rect width="120" height="120" fill="{bg}"/>{body}</svg>')

C = {}
# 01 one hop: arch (trajectory) + landing dot
C["01-arch-and-dot"] = [(arch(46, 84, 30, 16), INK), (disc(92, 77, 7), ACC)]
# 02 skipping stone: two shrinking hops then a dot (you -> friend -> friend of friend)
C["02-two-hops"] = [(arch(36, 82, 24, 13), INK), (arch(74, 82, 14, 5), INK), (disc(100, 77, 5), ACC)]
# 03 three dots joined by two thin arcs
p3 = (f'M22,80 A19,19 0 0 1 60,80 A19,19 0 0 1 98,80')
C["03-dots-and-arcs"] = "STROKE"
# 04 avatar-tile h: stem squares + quarter-circle shoulder + square leg
C["04-tile-h"] = [(rect(24, 20, 24, 80), INK), (qdisc(48, 76, 24, "tr").replace("M48,76", "M48,76"), INK),
                  (rect(72, 76, 24, 24), INK), (rect(48, 52, 24, 24), INK)]
# 05 dot over arch at the apex: a post mid-hop
C["05-apex-dot"] = [(arch(60, 92, 36, 20), INK), (disc(60, 30, 10), ACC)]
# 06 bouncing dots: decreasing dots along a parabola
C["06-bounce-dots"] = [(disc(26, 82, 14), INK), (disc(62, 42, 10), INK), (disc(94, 76, 7), ACC)]
# 07 dot + arch = h (ascender reduced to a dot that has just hopped)
C["07-dot-n"] = [(rect(28, 56, 16, 44), INK), (arch(60, 70, 32, 16), INK), (rect(76, 70, 16, 30), INK),
                 (rect(28, 70, 16, 0.01), INK), (disc(36, 32, 10), ACC)]
# 08 quarter-circle leap: quarter disc launch + dot landing in the corner
C["08-quarter-leap"] = [(f"M20,100 L20,52 A48,48 0 0 1 68,100 Z", INK), (disc(90, 34, 12), ACC)]
# 09 half-circle h: stem + semicircular shoulder, persimmon dot at the hop's landing
C["09-arc-h"] = [(rect(22, 18, 18, 82), INK), (f"M40,100 L40,70 A26,26 0 0 1 92,70 L92,100 L74,100 L74,70 A8,8 0 0 0 58,70 L58,100 Z", INK)]
# 10 hop as single stroke ribbon: dot -> arc -> dot (filled ends)
C["10-ribbon"] = "STROKE2"

def stroke_svg(d, extra):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120" width="120" height="120">'
            f'<rect width="120" height="120" fill="{PAPER}"/><path d="{d}" fill="none" stroke="{INK}" '
            f'stroke-width="7" stroke-linecap="butt"/>{extra}</svg>')

os.makedirs(OUT, exist_ok=True)
for k, v in C.items():
    if v == "STROKE":
        s = stroke_svg("M22,80 A19,19 0 0 1 60,80 A19,19 0 0 1 98,80".replace("M22,80","M22,80"),
                       f'<path d="{disc(22,80,9)}" fill="{INK}"/><path d="{disc(60,80,9)}" fill="{INK}"/><path d="{disc(98,80,9)}" fill="{ACC}"/>')
    elif v == "STROKE2":
        s = stroke_svg("M24,86 A36,36 0 0 1 96,86",
                       f'<path d="{disc(24,86,11)}" fill="{INK}"/><path d="{disc(96,86,11)}" fill="{ACC}"/>')
    else:
        s = svg(v)
    open(os.path.join(OUT, k + ".svg"), "w").write(s)
print("ok")

# ---- round 2: uniform stroke weight 18, dot diameter == weight ----
def n_shape(x, c, R, r, base=100):  # stem+arch+leg (lowercase n), left edge x, arch centre height c
    cx = x + R
    return (f"M{x},{base} V{c} A{R},{R} 0 0 1 {cx+R},{c} V{base} H{cx+r} V{c} "
            f"A{r},{r} 0 0 0 {cx-r},{c} V{base} Z")
R2 = {}
R2["04-tile-h"] = [(rect(24, 20, 24, 80), INK), ("M48,76 L48,52 A24,24 0 0 1 72,76 Z", INK), (rect(48, 76, 24, 24), INK), (rect(72, 76, 24, 24), INK)]
R2["11-dot-n"] = [(n_shape(30, 70, 30, 12), INK), (disc(39, 22, 9), ACC)]
R2["12-arch-dot"] = [(arch(46, 90, 30, 12), INK), (disc(96, 81, 9), ACC)]
# 13 hop-h: ascender stem + shoulder arch; the right leg is replaced by the landing dot
import math as _m
_y = 72 - _m.sqrt(32**2 - 14**2)
R2["13-hop-h"] = [(f"M28,100 V18 H46 V{_y:.3f} A32,32 0 0 1 92,72 H74 A14,14 0 0 0 46,72 V100 Z", INK), (disc(83, 91, 9), ACC)]
R2["14-hop-h-mono"] = [(f"M28,100 V18 H46 V{_y:.3f} A32,32 0 0 1 92,72 H74 A14,14 0 0 0 46,72 V100 Z", INK), (disc(83, 91, 9), INK)]
for k, v in R2.items():
    open(os.path.join(OUT, k + ".svg"), "w").write(svg(v))
