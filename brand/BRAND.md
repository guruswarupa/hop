# Hop brand

![Hop](readme-hero-light.png)

## The mark

A lowercase **h** whose right leg has been replaced by a dot.

The stem is you. The shoulder is the hop: one arc, up and over. The dot is your
post landing on a friend's phone. Read quickly it is simply "h"; read slowly it is
the product: a signed post travelling one hop to someone you know.

The persimmon dot is the only colour in the identity. Everything else is ink on paper.

### Why this one

Fourteen concepts are in [`explorations/`](explorations/) (see
[`contact-sheet.png`](explorations/contact-sheet.png), each shown at 240, 64, 32 and 16 px).

| Concept | Verdict |
| --- | --- |
| 01, 10, 12 arc and dot(s) | Tells the story literally but is generic: a "connection" icon any network could own. Too wide to fill a square icon; falls apart at 16 px. |
| 02, 03 two hops | Accurate (hop 1, hop 2) but busy; reads as "m" or a loading spinner. |
| 06 bouncing dots | Reads as a loading indicator. |
| 05 dot over arch | Reads as a generic person/user glyph. |
| 07, 11 dot over an n | Reads as "in" or as a person. |
| 04, 08, 09 avatar-tile shapes | On-vocabulary but static: nothing hops. |
| **13 hop-h** | **Chosen.** A letter (ownable, monogram-ready), a story (the hop and the landing), one colour accent, and one silhouette that survives 16 px. |

### Geometry

Built on a 24-unit grid (`tools/hopgeo.py` is the single source of truth; every
asset is generated from it):

```
stem       x 0..4, y 0..20          weight 4 = 1/5 of the height
shoulder   half annulus, centre (8, 13), outer radius 8, inner radius 4
           ends flat at y = 13, the centre line: the arc stops at the top of its fall
dot        centre (14, 18), radius 2.2
box        16 x 20 units, centred in 24 x 24 at (4, 2)
```

Optical corrections:

- The dot's radius is 2.2, not 2: a circle looks lighter than a bar of the same width,
  so it is enlarged 10% to carry the same weight as the 4-unit strokes.
- The dot overshoots the baseline by 0.2, as round letters do.
- The x-height (15/20) and stem weight (1/5) match Inter's proportions, so the mark sits
  naturally beside Inter text.
- The shoulder centre sits at 13, not 14: that gives a 2.8-unit gap between the
  shoulder's end and the top of the dot (more than half a stroke), which keeps the two
  apart at 16 px.
- In the app icon the mark is shifted 0.5 units right of geometric centre, because the
  full-height stem puts most of the weight on the left.

## Wordmark

"hop" in lowercase, drawn from the mark's own geometry rather than set in a font:
the same 4-unit weight, true-circle rounds, x-height 15/20, descender 6. The rounds
are 4.15 units thick (stems 4) so they look the same weight. Inter Display Bold was
tried first; next to the geometric mark its squarer shoulder looked like a different
family, while the custom letters rhyme with the mark.

All logo SVGs are outlines; no font is needed to display them.

## Lockups

| File | Use |
| --- | --- |
| `logo/hop-lockup-horizontal-{light,dark}.svg` / `.png` | Default. The mark is as tall as the wordmark from ascender to descender, so it reads as a symbol and not as a fourth letter. Gap = 2 mark weights. |
| `logo/hop-lockup-stacked-{light,dark}.svg` / `.png` | Square-ish spaces (splash, About screen). |
| `logo/hop-mark*.svg` / `.png` | Mark alone: colour (`hop-mark`, `hop-mark-dark`) and one-colour (`-mono-ink`, `-mono-paper`). |
| `logo/hop-wordmark-{ink,paper}.svg` / `.png` | Wordmark alone. |

The `*-bg.svg` files include the background colour; the others are transparent.

**Clear space:** half the mark's height on every side. **Minimum size:** mark 16 px
(use the app icon as a favicon below 24 px), horizontal lockup 72 px wide.

**Don't:** recolour the stem, put the dot in any colour but persimmon or the text
colour, add effects (shadow, glow, gradient, outline), rotate, re-space, or set "hop"
in a font next to the mark.

## Colour

Fixed by product. Persimmon is used sparingly: the dot in the logo, the one primary
action on a screen, unread markers. Never for large areas or body text.

| Token | Light | Dark |
| --- | --- | --- |
| background (paper) | `#FAF8F5` | `#0B0B0C` |
| surface (cards, sheets) | `#FAF8F5` (separate with hairlines) | `#161618` |
| text (ink) | `#111214` | `#F2F1EE` |
| secondary text | `#6B6B70` | `#8E8E93` |
| hairline (dividers, borders) | `#E7E4DE` | `#232326` |
| accent (persimmon) | `#FF5B2E` | `#FF6A3D` |

App icon: ink background `#111214`, mark `#F2F1EE`, dot `#FF6A3D`.

Machine-readable: [`tokens/tokens.json`](tokens/tokens.json), [`tokens/tokens.css`](tokens/tokens.css).

Contrast: persimmon on paper is 2.9:1, so on light backgrounds use it for shapes and
fills (dots, a filled button with ink or white text checked separately), never for text.
Dark persimmon on `#0B0B0C` is 6.9:1 and is fine for text. Secondary text is 5.0:1
(light) and 6.0:1 (dark).

## Type

**Inter** for everything in the UI (Inter Display for sizes of 28 and up if bundled).
Suggested scale (sp): display 28/34 bold, -2% tracking; title 20/26 semibold, -1%;
body 16/22 regular; body strong 16/22 semibold; meta 14/18 regular in secondary
colour; label 13/16 medium. Use tabular figures for counts and times. Never use the
wordmark letters as a font.

## Android

Generated by `tools/build.py` into `android/app/src/main/res/`:

- `drawable/ic_launcher_background.xml`: full-bleed ink.
- `drawable/ic_launcher_foreground.xml`: the mark at 2 dp per unit (32 x 40 dp) inside
  the 108 dp canvas; its farthest corner is 26.4 dp from the centre, inside the 33 dp
  safe radius.
- `drawable/ic_launcher_monochrome.xml`: same geometry, one colour, for themed icons.
- `mipmap-anydpi-v26/ic_launcher.xml`, `ic_launcher_round.xml`: adaptive icons with
  `<monochrome>`.
- `mipmap-*/ic_launcher.png`, `ic_launcher_round.png`: legacy 48 to 192 px.
- `drawable/hop_mark.xml`: mark on a 24 dp grid; paths named `h` and `dot`.
- `drawable/hop_wordmark.xml`: wordmark, 24 dp tall (ascender top 0, baseline 20,
  descender 26 in the viewport); one path, `hop`.

`hop_mark` and `hop_wordmark` are filled with ink `#111214`. Always tint them:
`Icon(painterResource(R.drawable.hop_mark), null, tint = ...)` or
`Image(..., colorFilter = ColorFilter.tint(...))`, so they follow light and dark themes.
For the two-colour mark in Compose, draw `hop_mark` tinted with the text colour and
overlay a persimmon circle at (14, 18) r 2.2 on the 24 grid, or use the PNG/SVG.

## Other art

- `readme-hero-light.png`, `readme-hero-dark.png` (1600 x 640): lockup, one line of
  copy, and the hop diagram: you, friend, friend of a friend, joined by the same
  semicircle as the mark's shoulder, with the post (the persimmon dot) on its second hop.
- `social-preview-1280x640.png`: GitHub social preview.
- `play/icon-512.png`, `play/feature-1024x500.png`: Google Play.
- `icon/`: full-bleed and round icon at 1024, favicons at 16/32/48.

## Rebuilding

```
python3 -m venv venv && venv/bin/pip install fonttools uharfbuzz pillow
brew install librsvg
# Inter 4.1 from https://github.com/rsms/inter/releases (OFL); point at extras/ttf
HOP_FONTS=/path/to/Inter-4.1/extras/ttf venv/bin/python brand/tools/build.py
```

Inter is only needed for the copy line in the hero, social and Play images; all text
is converted to outlines.
