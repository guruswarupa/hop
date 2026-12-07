"""Hop mark geometry. One source of truth for every asset.

Grid: 24 units. The mark occupies a 16 x 20 box (plus 0.2 optical overshoot on the dot).
  stem      x 0..4,  y 0..20           (weight 4 = 1/5 of the height, same ratio as Inter Bold)
  shoulder  half annulus, centre (8, C), outer R 8, inner r 4 (weight 4)
  dot       centre (14, 18), radius 2.2: a touch larger than the weight-4 stroke so it
            reads as equally heavy, and overshoots the baseline by 0.2 like a round letter.
The right leg of a lowercase h is replaced by the dot: the shoulder is the hop, the dot
is the post landing.
"""
import math

C = 13.0          # shoulder centre height (x-height 15/20 = 0.75, the ratio of Inter)
DOT_R = 2.2
DOT_C = (14.0, 18.0)
W, H = 16.0, 20.0

def f(v):
    s = f"{v:.3f}".rstrip("0").rstrip(".")
    return "0" if s == "-0" else s

def mark_paths(x0=0.0, y0=0.0, s=1.0, c=C, dot_r=DOT_R, dot_c=DOT_C):
    """Return (h_path, dot_path) as absolute SVG/VectorDrawable path data."""
    X = lambda u: f(x0 + u * s)
    Y = lambda v: f(y0 + v * s)
    S = lambda v: f(v * s)
    yj = c - math.sqrt(8 ** 2 - 4 ** 2)      # where the outer shoulder meets the stem
    h = (f"M{X(0)},{Y(20)}V{Y(0)}H{X(4)}V{Y(yj)}"
         f"A{S(8)},{S(8)} 0 0 1 {X(16)},{Y(c)}H{X(12)}"
         f"A{S(4)},{S(4)} 0 0 0 {X(4)},{Y(c)}V{Y(20)}Z")
    cx, cy = dot_c
    dot = (f"M{X(cx - dot_r)},{Y(cy)}A{S(dot_r)},{S(dot_r)} 0 1 0 {X(cx + dot_r)},{Y(cy)}"
           f"A{S(dot_r)},{S(dot_r)} 0 1 0 {X(cx - dot_r)},{Y(cy)}Z")
    return h, dot

def circle_path(cx, cy, r):
    return (f"M{f(cx - r)},{f(cy)}A{f(r)},{f(r)} 0 1 0 {f(cx + r)},{f(cy)}"
            f"A{f(r)},{f(r)} 0 1 0 {f(cx - r)},{f(cy)}Z")

# ---- custom wordmark "hop", drawn from the same vocabulary as the mark ----
# Same 20-unit ascender, weight 4, x-height 15 (C=13 shoulder). Rounds overshoot by O.
O = 0.25
XH = 20 - 15          # x-height line y
RO = (15 + 2 * O) / 2  # outer radius of o / bowl of p
RI = RO - 4.15         # rounds are a hair heavier than stems so they read the same weight
OC = XH + 7.5          # centre y of o and bowl (=12.5)
GAP_HO, GAP_OP = 2.6, 2.6
DESC = 6.0

def wordmark_paths(x0=0.0, y0=0.0, s=1.0, gap_ho=GAP_HO, gap_op=GAP_OP):
    """Return (path, width_units). Box: y 0..26 (ascender top..descender), baseline at 20."""
    X = lambda u: f(x0 + u * s); Y = lambda v: f(y0 + v * s); S = lambda v: f(v * s)
    yj = C - math.sqrt(8 ** 2 - 4 ** 2)
    h = (f"M{X(0)},{Y(20)}V{Y(0)}H{X(4)}V{Y(yj)}A{S(8)},{S(8)} 0 0 1 {X(16)},{Y(C)}V{Y(20)}H{X(12)}V{Y(C)}"
         f"A{S(4)},{S(4)} 0 0 0 {X(4)},{Y(C)}V{Y(20)}Z")
    ox = 16 + gap_ho + RO
    ring = lambda cx, r, sweep: (f"M{X(cx - r)},{Y(OC)}A{S(r)},{S(r)} 0 1 {sweep} {X(cx + r)},{Y(OC)}"
                                 f"A{S(r)},{S(r)} 0 1 {sweep} {X(cx - r)},{Y(OC)}Z")
    o = ring(ox, RO, 1) + ring(ox, RI, 0)
    px = ox + RO + gap_op            # left edge of p stem
    bx = px + RO                     # bowl centre: bowl outer-left tangent to stem's left edge
    # stem of p unioned with bowl: outer contour = stem rect + bowl outer circle (non-zero fill)
    # stem top sits exactly where the bowl's outer curve crosses the stem's right edge,
    # so the join is clean (no spur) and the bowl alone carries the x-height overshoot
    pt = OC - math.sqrt(RO ** 2 - (RO - 4) ** 2)
    p = (f"M{X(px)},{Y(pt)}H{X(px + 4)}V{Y(20 + DESC)}H{X(px)}Z" + ring(bx, RO, 1) + ring(bx, RI, 0))
    return h + o + p, px + 2 * RO
