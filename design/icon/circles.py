#!/usr/bin/env python3
"""The app icon "Circles on plum" (the owner's pick, 2026-12-30, for the
test copy so far): five see-through circles, one full one among them.

Writes, next to this file, svg/circles[-small][-dark|-tinted].svg: the full
square, 1024 x 1024. The small one is for 40 pixels and less. It overwrites
only those six files. Then `swift design/icon/circles.swift` makes the test
copy's icon from them.

    python3 -I design/icon/circles.py
"""
import os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "svg")

# Ground top and bottom, the circles.
COLOURS = {
    "": ("#8a3569", "#5f2047", "#fbe3ef"),
    "-dark": ("#43193a", "#210b1b", "#eeb3d1"),
    "-tinted": ("#3a3a3c", "#1c1c1e", "#f2f2f4"),
}
# How much of the colour all but the last have; then x, y and radius, back
# to front.
LARGE = (0.34, ((496.3, 472.1, 360.0), (579.9, 606.3, 323.7), (342.7, 510.2, 269.5), (478.2, 727.4, 180.2), (331.6, 668.0, 112.3)))
SMALL = (0.40, ((495.0, 468.9, 389.2), (585.5, 614.0, 350.0), (329.0, 510.1, 291.3), (475.4, 744.9, 194.8), (316.9, 680.7, 121.4)))


def icon(colours, small):
    top, bottom, colour = colours
    seen, circles = SMALL if small else LARGE
    parts = ['<rect width="1024" height="1024" fill="url(#ground)"/>']
    for i, (x, y, r) in enumerate(circles):
        see = "" if i == len(circles) - 1 else f' fill-opacity="{seen}"'
        parts.append(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{colour}"{see}/>')
    ground = (f'<defs><linearGradient id="ground" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/>'
              f'<stop offset="1" stop-color="{bottom}"/></linearGradient></defs>')
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">'
            + ground + "".join(parts) + "</svg>\n")


if __name__ == "__main__":
    for look, colours in COLOURS.items():
        for size in ("", "-small"):
            with open(f"{OUT}/circles{size}{look}.svg", "w") as f:
                f.write(icon(colours, bool(size)))
