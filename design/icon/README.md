# The iPhone's icon, and the Mac's and the website's before: "The L"

The snail Limaci facing left: its neck and foot are a capital L, with the shell in the corner. Chosen by the owner on 2026-12-29.

| File | What it is |
|---|---|
| `svg/limaci.svg`, `-dark`, `-tinted` | The whole icon, 1024 x 1024, a full square without round corners. |
| `svg/limaci-small.svg`, `-dark`, `-tinted` | The same for 32 pt and under: thicker lines, larger eyes, no mouth. |
| `limaci.py` | Draws those six (Python 3, no dependencies). |
| `limaci.swift` | Makes the iPhone app's pictures from them (light, dark and tinted); the iPhone app isn't in the public copy. |

```sh
python3 -I design/icon/limaci.py
swift design/icon/limaci.swift
```

# The Mac's icon: "Snail on violet plum"

The snail Limaci facing right, glowing on a violet plum ground; its shell is a limaçon, the curve that Limaci is named after. The owner's pick of 2026-12-31, for the Mac app and its test copy. The website and the account pages keep the first, darker one (`svg/site/`). The iPhone still has "The L".

`snail.py` draws `svg/snail.svg`, `-dark`, `-tinted` and the three `svg/snail-small*.svg` (40 pixels and less: a bigger face, a dark shell, no mouth, no thin lines); `snail.swift` makes `snail.icns` from the light ones, and the same file as the app's `assets/AppIcon.icns`. The website's icons are made from `svg/site/`, and the ones on the Mac app's packs page (`assets/icon*.svg`) from these.

```sh
python3 -I design/icon/snail.py
swift design/icon/snail.swift
```

# The Mac's icon on 2026-12-30: "Circles on plum"

Five see-through circles on a plum ground, one of them full. Not used any more. Name a place for the .icns: without one, `circles.swift` overwrites the app's own icon.

`circles.py` draws `svg/circles.svg`, `-dark`, `-tinted` and the three `svg/circles-small*.svg` (40 pixels and less); `circles.swift` makes `circles.icns` from the light ones, and the same file as the app's `assets/AppIcon.icns`.

```sh
python3 -I design/icon/circles.py
swift design/icon/circles.swift <new .icns>
```

# The icon before it: heartwood (H3c v2)

It shows a cut log: rings around a dark heart, with a knot where a branch grew. Years of practice, and a note growing from the one before it.

The apps used the `H3c-purpleheart` variant listed below until 2026-12-29; the wood-tone drawing is the one `gen.py` makes.

**The icon never takes the accent colour.** Its colours are its own, in light and dark. If the app's accent changes, the icon stays as it is.

## Files

| File | What it is |
|---|---|
| `svg/H3c.svg` | The whole icon, light, 1024 × 1024. |
| `svg/H3c-dark.svg` | The whole icon, dark: the same wood, quieter. |
| `layers/H3c-0-background.svg` | Light layers, back to front, for Icon Composer (Liquid Glass): the warm field, |
| `layers/H3c-1-disc.svg` | the log's face and bark rim, |
| `layers/H3c-2-rings.svg` | the growth rings, |
| `layers/H3c-3-heart.svg` | the heartwood, |
| `layers/H3c-4-branch.svg` | and the knot. |
| `layers/H3c-dark-*.svg` | The same five layers, dark. |
| `layers/H3c-purpleheart-*.svg` | layers/H3c-purpleheart-*: icon C split into ground, disc, rings, heart and branch, for a layered .icon; the ground stays its own layer. Not drawn by `gen.py`. |
| `gen.py` | The script that draws them (Python 3, no dependencies). |
| `svg/H3c-purpleheart.svg` | H3c-purpleheart: icon C, chosen 2026-12-20, Purpleheart ground #8a3569→#6a2550, rings #e6a3cc / #f7e6ee, heart #7a2d5c. Not drawn by `gen.py`. |
| `H3c-purpleheart-1024.png` | Icon C as full-bleed square artwork, 1024 × 1024. |
| `H3c-purpleheart-macos-1024.png` | Icon C in the macOS shape with its shadow, for previews only. |
| `svg/H3c-purpleheart-small.svg` | H3c-purpleheart-small: the small master of icon C, for 16–32 px (favicon, Finder list, menus). Use it below 48 px; it has two thick rings, a larger heart and a bolder branch. |
| `H3c-purpleheart-small-{16,32,64}.png` | The small master at 16, 32 and 64 px. |

The SVGs hold only shapes and colours: no metadata, names or paths.

## Colours

| | Light | Dark |
|---|---|---|
| Field (gradient) | #f3e2c4 → #e9d2ac | #2a1a12 → #1b100b |
| Bark rim and the knot | #3d2313 | #1a0e07 |
| The log's face (sapwood) | #f2d8ab | #a3744a |
| Ring bands | #d49a5e, #f2d8ab, #d49a5e | the same as light |
| Heart | #6a2e16 | #2a1209 |

## Drawing it again

```sh
python3 -I design/icon/gen.py
```

It draws only this icon, light and dark, and overwrites only the 12 SVGs here; it deletes nothing. On 2026-12-20 it reproduced every file byte for byte, both in place and in an empty folder.

The ring bands are fixed in the light sapwood tones (#d49a5e, #f2d8ab) for the dark icon too. That's how the chosen dark icon was drawn, so the script keeps it.
