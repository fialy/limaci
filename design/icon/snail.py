#!/usr/bin/env python3
"""The app icon "Snail on violet plum": plum B turned 20 degrees
towards violet, at the same lightness (the owner likes it, 2026-12-31).

    python3 -I design/icon/snail.py [<folder>]

Writes svg/snail.svg, -dark, -tinted and svg/snail-small.svg, -dark,
-tinted (40 pixels and less: a bigger face, no mouth, no thin lines).
Python 3, no dependencies. The shell is a limacon, r = 1 + k cos t, the
curve that Limaci is named after. No SVG filters: macOS doesn't draw them.
"""
import math
import pathlib
import sys

LOOKS = {
    "": dict(hi="#fdf6fe", mid="#e7bae9", lo="#944b99", dk="#542159", ink="#331239", glow="#f1bcf7", b0="#bb52c6", b1="#6e287f", line="#ffffff", shell=("#944b99", "#814087", "#6e3172", "#552459")),
    "-dark": dict(hi="#f6e7f8", mid="#d3a4d7", lo="#803f84", dk="#421a46", ink="#250c29", glow="#d79edc", b0="#863d94", b1="#3a1747", line="#fdeef7", shell=("#803f84", "#6f3574", "#5b285f", "#451d48")),
    "-tinted": dict(hi="#ffffff", mid="#d6d6da", lo="#7c7c82", dk="#3a3a3e", ink="#161618", glow="#cfcfd4", b0="#3a3a3c", b1="#121214", line="#ffffff"),
}


def mix(a, b, f):
    p = lambda h: [int(h[i:i + 2], 16) for i in (1, 3, 5)]
    return "#" + "".join(f"{round(x + (y - x) * f):02x}" for x, y in zip(p(a), p(b)))


def limacon(k, side, cx, cy, turn=math.radians(-100), n=120):
    """The curve, its longer side `side`, its box's middle at cx, cy."""
    pts = []
    for i in range(n + 1):
        t = i / n * 2 * math.pi
        r = 1 + k * math.cos(t)
        pts.append((r * math.cos(t + turn), r * math.sin(t + turn)))
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    z = side / max(max(xs) - min(xs), max(ys) - min(ys))
    mx, my = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2
    return [((x - mx) * z + cx, (y - my) * z + cy) for x, y in pts]


def d(pts, close=True):
    return "M" + "L".join(f"{x:.2f} {y:.2f}" for x, y in pts) + ("Z" if close else "")


def glow(path, colour, width, total):
    """A soft light round `path`: wide, faint lines on top of each other."""
    n = 10
    one = 1 - (1 - total) ** (1 / n)
    return "".join(f'<path d="{path}" fill="none" stroke="{colour}" stroke-opacity="{one:.4f}" stroke-width="{width * (i / n) ** 1.3:.2f}" stroke-linejoin="round"/>' for i in range(n, 0, -1))


def draw(look, small):
    c = LOOKS[look]
    if small:
        cx, cy, side, k = 37, 52, 60, 2.35
        body = "M9 86C9 77 20 77 38 77C54 77 60 70 61 56C62 41 69 34 80 34C91 34 96 42 95 53C93 75 82 88 60 88L13 88C10 88 9 87.500 9 86Z"
        feelers, fw, tip, tips = "M75 37L69 19M86 37L91 19", 5.5, 4.6, ((69, 19), (91, 19))
        ex, ey, gap, r, zoom, line = 80, 51, 6, 3.5, 0.93, 6.5
    else:
        cx, cy, side, k = 38, 53, 56.7, 2.3
        body = "M10 84C10 75.500 20 76 38 76C55 76 60 70 61.500 56C63 41 69 34 79 34C90 34 94.500 42 93.500 52C91.500 73 80 86 58 86L14 86C11.500 86 10 85.500 10 84Z"
        feelers, fw, tip, tips = "M74 36Q72 27 67.500 22M84.500 36Q86.500 27 90.500 22.500", 3.6, 3.6, ((67, 21.5), (91, 22))
        ex, ey, gap, r, zoom, line = 80.5, 48, 5, 2.5, 0.9, 4
    shell = limacon(k, side, cx, cy)
    o = glow(body, c["glow"], 14, 0.3)
    o += f'<path d="{feelers}" stroke="{c["mid"]}" stroke-width="{fw}" stroke-linecap="round" fill="none"/>'
    o += "".join(f'<circle cx="{x}" cy="{y}" r="{tip}" fill="{c["hi"]}"/>' for x, y in tips)
    o += f'<path d="{body}" fill="url(#body)"/>'
    o += f'<circle cx="{cx}" cy="{cy}" r="{side * 0.78:.1f}" fill="url(#shine)"/>'
    o += f'<path d="{d(shell)}" fill="{c["lo"]}"/><path d="{d(shell)}" fill="url(#light)"/>'
    if not small:
        for i in range(6):  # the same curve, step by step, inside the shell
            f = (i + 1) / 7
            z = 0.96 - 0.5 * (1 - f)
            p = [((x - cx) * z + cx - (1 - f) * 1.5, (y - cy) * z + cy + (1 - f) * 11) for x, y in limacon(1.02 + f * (k - 1.02), side, cx, cy)]
            o += f'<path d="{d(p)}" fill="{c["glow"]}" fill-opacity="0.09" stroke="{c["hi"]}" stroke-width="{0.7 + 0.6 * f:.2f}" stroke-opacity="{0.25 + 0.35 * f:.2f}"/>'
    n = len(shell)
    o += f'<path d="{d(shell[n // 3:2 * n // 3 + 1])}" fill="{c["hi"]}" fill-opacity="{(0.12 if "shell" in c else 0.35) if small else 0.75}"/>'
    o += f'<path d="{d(shell)}" fill="none" stroke="{c["line"]}" stroke-width="{line}" stroke-linejoin="round"/>'
    o += "".join(f'<ellipse cx="{ex + s * gap}" cy="{ey}" rx="{r}" ry="{r * 1.35:.3f}" fill="{c["ink"]}"/>' for s in (-1, 1))
    if not small:
        o += f'<path d="M{ex - gap * 0.42:.2f} {ey + r * 1.9:.2f}q{gap * 0.42:.2f} {r * 1.3:.2f} {gap * 0.84:.2f} 0" fill="none" stroke="{c["ink"]}" stroke-width="1.5" stroke-linecap="round"/>'
    # The small drawing has a dark shell, so that the small loop stays clear.
    light = c["shell"] if small and "shell" in c else (c["hi"], c["glow"], c["lo"], mix(c["lo"], c["dk"], 0.6))
    stop = lambda at, colour, seen=1: f'<stop offset="{at}" stop-color="{colour}"' + (f' stop-opacity="{seen}"' if seen != 1 else "") + "/>"
    defs = (
        f'<radialGradient id="ground" gradientUnits="userSpaceOnUse" cx="512" cy="512" r="820">{stop(0, c["b0"])}{stop(1, c["b1"])}</radialGradient>'
        f'<radialGradient id="halo" gradientUnits="userSpaceOnUse" cx="512" cy="512" r="512">{stop(0, c["glow"], 0.5)}{stop(1, c["glow"], 0)}</radialGradient>'
        f'<radialGradient id="shine" gradientUnits="userSpaceOnUse" cx="{cx}" cy="{cy}" r="{side * 0.78:.1f}">{stop(0.6, c["glow"], 0.55)}{stop(0.72, c["glow"], 0.27)}{stop(0.86, c["glow"], 0.08)}{stop(1, c["glow"], 0)}</radialGradient>'
        f'<linearGradient id="body" gradientUnits="userSpaceOnUse" x1="60" y1="34" x2="45" y2="88">{stop(0, "#ffffff" if look != "-dark" else c["hi"])}{stop(0.45, c["mid"])}{stop(1, mix(c["mid"], c["lo"], 0.75))}</linearGradient>'
        f'<radialGradient id="light" gradientUnits="userSpaceOnUse" cx="38" cy="66" r="42">{stop(0, light[0])}{stop(0.3, light[1])}{stop(0.7, light[2])}{stop(1, light[3])}</radialGradient>'
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024"><defs>{defs}</defs>'
        f'<rect width="1024" height="1024" fill="url(#ground)"/><circle cx="512" cy="512" r="512" fill="url(#halo)"/>'
        f'<g transform="translate(512 512) scale({10.24 * zoom:.4f}) translate(-51.5 -52)">{o}</g></svg>\n'
    )


def main():
    out = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parent / "svg"
    for look in LOOKS:
        for small in (False, True):
            (out / f"snail{'-small' if small else ''}{look}.svg").write_text(draw(look, small))


if __name__ == "__main__":
    main()
