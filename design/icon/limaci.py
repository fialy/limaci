#!/usr/bin/env python3
"""The app icon "The L" (chosen by the owner, 2026-12-29): the snail Limaci,
its neck and foot a capital L with the shell in the corner.

Writes, next to this file, svg/limaci[-small][-dark|-tinted].svg: the full
square, 1024 x 1024. The small one is for 32 pt and under. It overwrites
only those six files. Then `swift design/icon/limaci.swift` makes the Mac's
and the iPhone's pictures from them.

    python3 -I design/icon/limaci.py
"""
import math, os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "svg")

# Ground top and bottom, body, dark body, shell, spiral, eye white, pupil.
COLOURS = {
    "": ("#fcf5e8", "#ecdcc0", "#c98f5c", "#7c4e2c", "#7a2d5c", "#f3d3e4", "#fffdf8", "#2a1d14"),
    "-dark": ("#2f2016", "#170e09", "#dcb68c", "#5f3d25", "#b8628f", "#fbe3ef", "#fbf4e8", "#1a120d"),
    "-tinted": ("#3a3a3c", "#1c1c1e", "#c4c4c8", "#2c2c2e", "#77777c", "#f2f2f4", "#ffffff", "#1c1c1e"),
}
# Stalks, neck and foot, the spiral's turns and width, eyes, their outline, pupils.
LARGE = (52, 128, 2.15, 46, 84, 16.8, 45.36)
SMALL = (62, 142, 1.55, 60, 96, 19.2, 51.84)


def spiral(turns):
    pts = []
    for i in range(91):
        r, a = 18 + 149.24 * i / 90, 0.3 * math.pi + i / 90 * turns * 2 * math.pi
        pts.append(f"{604 + r * math.cos(a):.2f} {524 + r * math.sin(a):.2f}")
    return "M" + " L".join(pts)


def icon(colours, small):
    top, bottom, body, dark, shell, coil, white, pupil = colours
    stalks, foot, turns, coil_w, eye, line, pupil_r = SMALL if small else LARGE

    def stroke(d, colour, width):
        return f'<path d="{d}" fill="none" stroke="{colour}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>'

    parts = [
        f'<rect width="1024" height="1024" fill="url(#ground)"/>',
        stroke("M286 470 L232 262", body, stalks),
        stroke("M352 470 L398 262", body, stalks),
        stroke("M319 470 V690 Q319 772 401 772 H800", body, foot),
        f'<circle cx="604" cy="524" r="226" fill="{shell}"/>',
        stroke(spiral(turns), coil, coil_w),
    ]
    parts += [f'<circle cx="{x}" cy="250" r="{eye}" fill="{white}" stroke="{dark}" stroke-width="{line}"/>' for x in (226, 404)]
    parts += [f'<circle cx="{x}" cy="258" r="{pupil_r}" fill="{pupil}"/>' for x in (222, 400)]
    if not small:
        parts.append(stroke("M276 560 Q306 590 340 566", dark, 20))
    ground = (f'<defs><linearGradient id="ground" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/>'
              f'<stop offset="1" stop-color="{bottom}"/></linearGradient></defs>')
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">'
            + ground + "".join(parts) + "</svg>\n")


if __name__ == "__main__":
    for look, colours in COLOURS.items():
        for size in ("", "-small"):
            with open(f"{OUT}/limaci{size}{look}.svg", "w") as f:
                f.write(icon(colours, bool(size)))
