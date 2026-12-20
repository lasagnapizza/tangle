#!/usr/bin/env python3
"""Draws the Tangle Browser brand assets in this folder.

    python3 brand/make.py                      # the mark, Bobbin's moods and the icons
    python3 brand/make.py --font Fredoka.ttf   # also the lockups, with the name as outlines

The mark is one curve, a thread that loops twice:

    x(t) = a*t - bx*sin(t)        y(t) = -by*cos(t)        t from -ext*pi to (2 + ext)*pi

Each loop is an eye and the dip between them is the smile. `--font` takes the
Fredoka variable font (OFL, github.com/google/fonts, ofl/fredoka) and needs fontTools.
"""
import argparse
import math
import pathlib

HERE = pathlib.Path(__file__).parent

NIGHT, THREAD, CHALK, DIM = "#15172B", "#FF5A4A", "#F6F1E7", "#A9ADCB"
DIM_ON_CHALK = "#55577A"

WIDE = dict(a=0.92, bx=2.35, by=2.1, ext=0.8)    # the mark and the lockups
ICON = dict(a=0.78, bx=2.2, by=2.15, ext=0.82)   # a squarer cut for the app icon


class Thread:
    """The curve, fitted to a box 160 wide with room for a stroke of 9 to 10."""

    def __init__(self, a, bx, by, ext, steps=44, width=160.0, pad=10.0):
        t0, t1 = -math.pi * ext, (2 + ext) * math.pi
        raw = [(a * t - bx * math.sin(t), -by * math.cos(t)) for t in (t0 + (t1 - t0) * i / steps for i in range(steps + 1))]
        xs, ys = [p[0] for p in raw], [p[1] for p in raw]
        s = (width - 2 * pad) / (max(xs) - min(xs))
        self.w, self.h = width, (max(ys) - min(ys)) * s + 2 * pad
        self.pts = [((x - min(xs)) * s + pad, (y - min(ys)) * s + pad) for x, y in raw]
        self.unit = s * by                      # half the height of a loop
        # Where the thread crosses itself under each loop: a*u = bx*sin(u).
        u = 2.0
        for _ in range(60):
            u -= (a * u - bx * math.sin(u)) / (a - bx * math.cos(u))
        cross = -by * math.cos(u)
        eye_y = (-by * 0.56 + cross * 0.44 - min(ys)) * s + pad
        self.eyes = [((a * tc - min(xs)) * s + pad, eye_y) for tc in (0.0, 2 * math.pi)]

    def path(self):
        """The points joined by a smooth curve (Catmull-Rom, as cubic Beziers)."""
        p, n = self.pts, len(self.pts)
        d = f"M{p[0][0]:.1f} {p[0][1]:.1f}"
        for i in range(n - 1):
            p0, p1, p2, p3 = p[max(i - 1, 0)], p[i], p[i + 1], p[min(i + 2, n - 1)]
            d += (f"C{p1[0] + (p2[0] - p0[0]) / 6:.1f} {p1[1] + (p2[1] - p0[1]) / 6:.1f} "
                  f"{p2[0] - (p3[0] - p1[0]) / 6:.1f} {p2[1] - (p3[1] - p1[1]) / 6:.1f} {p2[0]:.1f} {p2[1]:.1f}")
        return d

    def pupils(self, mood, fill, look=(0.18, 0.0)):
        u, r = self.unit, self.unit * 0.27
        (lx, ly), (rx, ry) = self.eyes

        def dot(ex, ey, lk=look, rr=r):
            return f'<circle cx="{ex + u * lk[0]:.1f}" cy="{ey + u * lk[1]:.1f}" r="{rr:.1f}" fill="{fill}"/>'

        def arc(ex, ey, up=True):
            k = -1 if up else 1
            return (f'<path d="M{ex - r:.1f} {ey - k * r * 0.35:.1f}Q{ex:.1f} {ey + k * r * 1.15:.1f} {ex + r:.1f} {ey - k * r * 0.35:.1f}" '
                    f'fill="none" stroke="{fill}" stroke-width="{r * 0.62:.1f}" stroke-linecap="round"/>')

        def half(ex, ey):
            cx, cy = ex + u * 0.1, ey + u * 0.12
            return f'<path d="M{cx - r:.1f} {cy:.1f}A{r:.1f} {r:.1f} 0 0 0 {cx + r:.1f} {cy:.1f}Z" fill="{fill}"/>'

        return {
            "curious": dot(lx, ly) + dot(rx, ry),
            "back": dot(lx, ly, (-0.18, 0.0)) + dot(rx, ry, (-0.18, 0.0)),
            "pleased": arc(lx, ly) + arc(rx, ry),
            "dozing": half(lx, ly) + half(rx, ry),
            "startled": dot(lx, ly, (0.0, 0.02), r * 0.6) + dot(rx, ry, (0.0, 0.02), r * 0.6),
            "wink": dot(lx, ly) + arc(rx, ry, up=False),
            "none": "",
        }[mood]

    def body(self, line, pupil, mood="curious", stroke=9.0):
        return (f'<path d="{self.path()}" fill="none" stroke="{line}" stroke-width="{stroke:g}" stroke-linecap="round" stroke-linejoin="round"/>'
                + self.pupils(mood, pupil))


def svg(w, h, inner, title):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:g} {h:g}" width="{w:g}" height="{h:g}" role="img" aria-label="{title}">'
            f'<title>{title}</title>{inner}</svg>\n')


def write(name, text):
    (HERE / name).write_text(text)
    print("wrote", name)


def icon(size_hint, stroke, mood):
    """The icon cut on a Thread card, in a 512 box."""
    g = Thread(**ICON)
    k = 512 * 0.8 / g.w
    x, y = (512 - g.w * k) / 2, (512 - g.h * k) / 2
    return svg(512, 512,
               f'<rect width="512" height="512" rx="123" fill="{THREAD}"/>'
               f'<g transform="translate({x:.1f} {y:.1f}) scale({k:.4f})">{g.body(CHALK, NIGHT, mood, stroke)}</g>',
               f"Tangle Browser icon{size_hint}")


def outlines(font_path, text, weight):
    """The outlines of `text` in Fredoka at one weight, as (path data, advance), in font units, y down."""
    from fontTools.pens.svgPathPen import SVGPathPen
    from fontTools.pens.transformPen import TransformPen
    from fontTools.ttLib import TTFont
    from fontTools.varLib.instancer import instantiateVariableFont

    font = instantiateVariableFont(TTFont(font_path), {"wght": weight, "wdth": 100})
    glyphs, cmap, hmtx = font.getGlyphSet(), font.getBestCmap(), font["hmtx"]
    x, d = 0, ""
    for ch in text:
        name = cmap[ord(ch)]
        pen = SVGPathPen(glyphs)
        glyphs[name].draw(TransformPen(pen, (1, 0, 0, -1, x, 0)))
        d += pen.getCommands()
        x += hmtx[name][0]
    hhea = font["hhea"]
    return d, x, font["head"].unitsPerEm, hhea.ascent, -hhea.descent


def lockup(font_path, line, pupil, tangle, browser, title):
    size = 100.0                                   # the name is set at 100; the mark is 2.1 times that wide
    g = Thread(**WIDE)
    k = size * 2.1 / g.w
    mark_w, mark_h = g.w * k, g.h * k
    d1, adv1, upm, asc, desc = outlines(font_path, "tangle", 700)
    d2, adv2, _, _, _ = outlines(font_path, "browser", 500)
    f = size / upm
    # The name sits on the mark's centre line, as a line of text with no extra leading would.
    baseline = mark_h / 2 - size / 2 + (size - (asc + desc) * f) / 2 + asc * f
    x1 = mark_w + size * 0.36
    x2 = x1 + adv1 * f + size * 0.26
    width = x2 + adv2 * f + 4
    inner = (f'<g transform="scale({k:.4f})">{g.body(line, pupil)}</g>'
             f'<path transform="translate({x1:.1f} {baseline:.1f}) scale({f:.5f})" fill="{tangle}" d="{d1}"/>'
             f'<path transform="translate({x2:.1f} {baseline:.1f}) scale({f:.5f})" fill="{browser}" d="{d2}"/>')
    return svg(round(width), round(mark_h), inner, title)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--font", help="path to the Fredoka variable font, to draw the lockups")
    args = ap.parse_args()

    g = Thread(**WIDE)
    write("mark.svg", svg(g.w, g.h, g.body(THREAD, CHALK), "Tangle Browser"))
    write("mark-light.svg", svg(g.w, g.h, g.body(THREAD, NIGHT), "Tangle Browser"))
    write("mark-mono.svg", svg(g.w, g.h, g.body("currentColor", "currentColor"), "Tangle Browser"))
    for mood in ("curious", "back", "pleased", "dozing", "startled", "wink"):
        write(f"bobbin-{mood}.svg", svg(g.w, g.h, g.body(THREAD, CHALK, mood), f"Bobbin, {mood}"))
    write("icon.svg", icon("", 13, "curious"))
    write("icon-32.svg", icon(", for 24 to 47 pixels", 16, "curious"))
    write("icon-16.svg", icon(", under 24 pixels", 19, "none"))
    if args.font:
        write("lockup.svg", lockup(args.font, THREAD, CHALK, CHALK, DIM, "Tangle Browser"))
        write("lockup-light.svg", lockup(args.font, THREAD, NIGHT, NIGHT, DIM_ON_CHALK, "Tangle Browser"))
    else:
        print("no --font given: lockups left as they are")


if __name__ == "__main__":
    main()
