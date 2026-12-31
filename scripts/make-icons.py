#!/usr/bin/env python3
"""Draws the app icons on a 64 x 64 cell grid and writes every copy of them. Needs Pillow, and macOS for .icns.

`python3 scripts/make-icons.py` rewrites: the default icon of the web app, the extension, the Mac and iPhone apps,
the iPhone's alternate icons, and `ui/icons.ts`, which the in-app picker draws from. `--sheet FILE` also writes a
contact sheet of them all.
"""
import base64
import io
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
DESKTOP = ROOT / "crates/passcloud-desktop/icons"
CATALOG = ROOT / "crates/passcloud-desktop/gen/apple/Assets.xcassets"
N = 64

# ui/style.css, dark
GROUND, BLOCK, IRON = "#201f26", "#2d2c36", "#4d4c57"
INK, VIOLET, SELECT, PINK = "#ecebf0", "#8b75ff", "#6b50ff", "#ff60ff"
MINT, GREEN, AMBER, BLUE, BAD = "#00ffb2", "#12c78f", "#ffb587", "#4fbefe", "#ff577d"

BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]


def rgb(c):
    return tuple(int(c[i:i + 2], 16) for i in (1, 3, 5))


def mix(a, b, t):
    t = min(1, max(0, t))
    return "#" + "".join(f"{round(x + (y - x) * t):02x}" for x, y in zip(rgb(a), rgb(b)))


def ramp(a, b, lo, hi, axis="x", steps=8):
    """A stepped gradient, the way a terminal shades: whole bands, not a smooth blend."""
    def color(x, y):
        v = {"x": x, "y": y, "d": (x + y) / 2}[axis]
        t = (v - lo) / (hi - lo)
        return mix(a, b, int(min(.999, max(0, t)) * steps) / (steps - 1))
    return color


class Grid:
    def __init__(self, ground=GROUND):
        self.cells = [[ground] * N for _ in range(N)]

    def put(self, x, y, color):
        if 0 <= x < N and 0 <= y < N:
            self.cells[y][x] = color(x, y) if callable(color) else color

    def rect(self, x, y, w, h, color):
        for j in range(y, y + h):
            for i in range(x, x + w):
                self.put(i, j, color)

    def art(self, x, y, rows, color, s):
        for j, row in enumerate(rows):
            for i, on in enumerate(row):
                if on not in " .0":
                    self.rect(x + i * s, y + j * s, s, s, color)

    def where(self, inside, color, s=1):
        """Fills the s-by-s blocks whose centre passes `inside`, so big shapes step chunkily."""
        for y in range(0, N, s):
            for x in range(0, N, s):
                if inside(x + s / 2, y + s / 2):
                    self.rect(x, y, s, s, color)

    def hatch(self, x, y, w, h, color, period=6, width=2):
        """The header's rails: rows of the box-drawing diagonal."""
        for j in range(y, y + h):
            for i in range(x, x + w):
                if (i + j) % period < width:
                    self.put(i, j, color)

    def frame(self, x, y, w, h, t, color):
        self.rect(x, y, w, t, color)
        self.rect(x, y + h - t, w, t, color)
        self.rect(x, y, t, h, color)
        self.rect(x + w - t, y, t, h, color)


def disc(cx, cy, r):
    return lambda x, y: (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def cloud(cx=32, cy=36, k=1.0):
    parts = [disc(cx - 13 * k, cy + 3 * k, 9 * k), disc(cx - 1 * k, cy - 5 * k, 13 * k),
             disc(cx + 13 * k, cy + 2 * k, 10 * k)]
    base = lambda x, y: cx - 14 * k <= x <= cx + 14 * k and cy <= y <= cy + 12 * k
    return lambda x, y: y <= cy + 12 * k and (base(x, y) or any(p(x, y) for p in parts))


STAR = ["..1..", "1.1.1", ".111.", "1.1.1", "..1.."]


def keyhole(g, cx, cy, color, s=2):
    rows = ["..111..", ".11111.", "1111111", "1111111", ".11111.", "..111..", "..111..", ".11111.", ".11111."]
    g.art(cx - len(rows[0]) * s // 2, cy - len(rows) * s // 2, rows, color, s)


P = ["1111", "1001", "1111", "1000", "1000"]
C = ["1111", "1000", "1000", "1000", "1111"]


def block_p():
    g = Grid()
    g.hatch(0, 2, N, 10, SELECT, 6, 2)
    g.hatch(0, 52, N, 10, SELECT, 6, 2)
    g.art(18, 14, P, ramp(PINK, SELECT, 18, 46), 7)
    return g


def pixel_cloud():
    g = Grid()
    g.where(cloud(32, 34, 1.1), ramp(PINK, SELECT, 8, 56), 2)
    keyhole(g, 32, 35, GROUND)
    return g


def prompt():
    g = Grid()
    g.art(9, 17, ["100", "010", "001", "010", "100"], ramp(PINK, VIOLET, 9, 27), 6)
    g.rect(34, 17, 20, 30, MINT)
    keyhole(g, 44, 32, GROUND)
    return g


def masked():
    g = Grid(BLOCK)
    for at, color in enumerate((PINK, mix(PINK, SELECT, .5), VIOLET)):
        g.art(5 + at * 16, 22, STAR, color, 3)
    g.rect(54, 20, 4, 19, MINT)
    g.rect(6, 45, 52, 3, IRON)
    return g


def dithered_cloud():
    g = Grid()
    inside = cloud(32, 34, 1.12)
    for y in range(0, N, 2):
        for x in range(0, N, 2):
            if inside(x + 1, y + 1):
                # Solid at the top, thinning to nothing below: made, never stored.
                level = 1 - (y - 30) / 22
                if level > (BAYER[y // 2 % 4][x // 2 % 4] + .5) / 16:
                    g.rect(x, y, 2, 2, ramp(PINK, BLUE, 8, 56)(x, y))
    return g


def box_lock():
    g = Grid()
    violet = ramp(PINK, SELECT, 12, 56, "y")
    # Double-line box drawing for the body and the shackle.
    for x, y, w, h in ((12, 28, 40, 28), (18, 34, 28, 16)):
        g.frame(x, y, w, h, 2, violet)
    for inset in (0, 6):
        g.rect(18 + inset, 8 + inset, 28 - 2 * inset, 2, INK)
        g.rect(18 + inset, 8 + inset, 2, 20 - inset, INK)
        g.rect(44 - inset, 8 + inset, 2, 20 - inset, INK)
    g.rect(29, 38, 6, 8, MINT)
    return g


def negative_keyhole():
    g = Grid(SELECT)
    for y in range(0, N, 2):
        for x in range(0, N, 2):
            t = (x + y) / 126
            if t > (BAYER[y // 2 % 4][x // 2 % 4] + .5) / 16:
                g.rect(x, y, 2, 2, PINK)
    keyhole(g, 32, 32, GROUND, 5)
    return g


def window():
    g = Grid()
    g.rect(7, 10, 50, 44, BLOCK)
    g.frame(7, 10, 50, 44, 2, VIOLET)
    g.rect(9, 12, 46, 8, SELECT)
    g.hatch(25, 12, 28, 8, PINK, 5, 2)
    g.rect(12, 14, 4, 4, INK)
    g.rect(19, 14, 4, 4, INK)
    g.art(13, 27, ["10", "01", "10"], MINT, 4)
    for x in (25, 33, 41):
        g.rect(x, 31, 5, 5, INK)
    g.rect(13, 44, 38, 3, IRON)
    g.rect(13, 44, 22, 3, PINK)
    return g


def monogram():
    g = Grid()
    g.art(9, 12, P, PINK, 6)
    g.art(31, 22, C, VIOLET, 6)
    g.rect(9, 55, 46, 3, ramp(PINK, SELECT, 9, 55))
    return g


def key():
    g = Grid()
    bow = lambda x, y: max(abs(x - 18), abs(y - 32)) <= 12 and abs(x - 18) + abs(y - 32) <= 18
    hole = lambda x, y: max(abs(x - 18), abs(y - 32)) <= 5
    shade = ramp(AMBER, PINK, 6, 58)
    g.where(lambda x, y: bow(x, y) and not hole(x, y), shade, 2)
    g.rect(28, 28, 30, 8, shade)
    g.rect(42, 36, 6, 8, shade)
    g.rect(52, 36, 6, 12, shade)
    g.hatch(0, 52, N, 8, IRON, 6, 2)
    g.hatch(0, 4, N, 8, IRON, 6, 2)
    return g


def bracketed():
    g = Grid(SELECT)
    for x, turn in ((8, 1), (50, -1)):
        g.rect(x, 14, 6, 36, INK)
        for y in (14, 44):
            g.rect(x if turn > 0 else x - 6, y, 12, 6, INK)
    g.art(22, 22, STAR, MINT, 4)
    return g


def light_lock():
    g = Grid("#f7f6fb")
    g.rect(20, 9, 24, 6, GROUND)
    g.rect(16, 13, 8, 18, GROUND)
    g.rect(40, 13, 8, 18, GROUND)
    body = lambda x, y: 12 <= x <= 52 and 28 <= y <= 56
    for y in range(28, 56, 4):
        g.where(lambda x, j: body(x, j) and y <= j < y + 3, ramp("#b3209a", "#5b40ec", 28, 56, "y", 7))
    keyhole(g, 32, 42, "#f7f6fb")
    return g


def cloud_lock():
    """The default: the pixel cloud as the body of a padlock, its shackle standing above it."""
    g = Grid()
    # Legs run down behind the cloud; the corners are cut one step, twice.
    for x, y, w, h in ((27, 6, 10, 6), (23, 8, 4, 6), (37, 8, 4, 6), (19, 12, 6, 22), (39, 12, 6, 22)):
        g.rect(x, y, w, h, INK)
    g.where(cloud(32, 45, 1.05), ramp(PINK, SELECT, 8, 56), 2)
    keyhole(g, 32, 45, GROUND)
    return g


# The first is the default. The names are those of `AppIcon` in crates/passcloud-core/src/settings.rs.
ICONS = [
    ("cloudLock", "Cloud lock", cloud_lock),
    ("blockP", "Block P", block_p),
    ("pixelCloud", "Pixel cloud", pixel_cloud),
    ("prompt", "Prompt", prompt),
    ("masked", "Masked input", masked),
    ("ditherCloud", "Dither cloud", dithered_cloud),
    ("boxLock", "Box-drawn lock", box_lock),
    ("keyhole", "Dithered keyhole", negative_keyhole),
    ("window", "Terminal window", window),
    ("monogram", "PC monogram", monogram),
    ("key", "Pixel key", key),
    ("brackets", "Brackets", bracketed),
    ("scanLock", "Scanline lock", light_lock),
]


def svg(g):
    """One path per color, of the runs along each row."""
    ground, paths = g.cells[0][0], {}
    for y, row in enumerate(g.cells):
        x = 0
        while x < N:
            end = x
            while end < N and row[end] == row[x]:
                end += 1
            if row[x] != ground:
                paths.setdefault(row[x], []).append(f"M{x} {y}h{end - x}v1h-{end - x}z")
            x = end
    body = "".join(f'<path fill="{color}" d="{"".join(d)}"/>' for color, d in paths.items())
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {N} {N}" shape-rendering="crispEdges">'
            f'<path fill="{ground}" d="M0 0h{N}v{N}H0z"/>{body}</svg>\n')


def pixels(g):
    img = Image.new("RGB", (N, N))
    img.putdata([rgb(c) for row in g.cells for c in row])
    return img


def square(art, size):
    """Hard edges where the size is a whole number of cells; averaged where it is not."""
    if size % N == 0:
        return art.resize((size, size), Image.NEAREST)
    return art.resize((1024, 1024), Image.NEAREST).resize((size, size), Image.LANCZOS)


def rounded(art, size, margin=0.0):
    """The tile with the corner that macOS and iOS give it. A Mac icon also keeps a margin."""
    big = 4 * size
    edge = round(big * margin)
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).rounded_rectangle((edge, edge, big - edge - 1, big - edge - 1),
                                           radius=round((big - 2 * edge) * .2237), fill=255)
    inner = square(art, big - 2 * edge)
    tile = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    tile.paste(inner, (edge, edge))
    tile.putalpha(mask)
    return tile.resize((size, size), Image.LANCZOS)


def defaults(art, g):
    public = ROOT / "public"
    for name, size in (("favicon-32", 32), ("icon-128", 128), ("icon-192", 192), ("icon-512", 512)):
        square(art, size).save(public / f"icons/{name}.png")
    square(art, 180).save(public / "apple-touch-icon.png")
    (public / "icons/mark.svg").write_text(svg(g))

    mac = lambda size: rounded(art, size, 100 / 1024)
    for name, size in (("32x32", 32), ("128x128", 128), ("128x128@2x", 256)):
        mac(size).save(DESKTOP / f"{name}.png")
    mac(1024).save(DESKTOP / "icon.icns", append_images=[mac(s) for s in (16, 32, 64, 128, 256, 512)])
    mac(256).save(DESKTOP / "icon.ico", sizes=[(s, s) for s in (16, 32, 48, 256)])
    (DESKTOP / "icon.svg").write_text(svg(g))
    (DESKTOP / "ios.svg").write_text(svg(g))

    primary = CATALOG / "AppIcon.appiconset"
    for image in json.loads((primary / "Contents.json").read_text())["images"]:
        size = round(float(image["size"].split("x")[0]) * int(image["scale"][0]))
        square(art, size).save(primary / image["filename"])


def alternate(name, art):
    """An icon set that `setAlternateIconName` can name. Xcode cuts the other sizes from the one."""
    folder = CATALOG / f"AppIcon-{name}.appiconset"
    folder.mkdir(exist_ok=True)
    square(art, 1024).save(folder / "icon.png")
    contents = {"images": [{"filename": "icon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"}],
                "info": {"author": "xcode", "version": 1}}
    (folder / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n")


def module(arts):
    lines = ["// Written by scripts/make-icons.py. Each is 64 x 64; draw it with smoothing off.",
             "export const ICONS: Record<string, string> = {"]
    for name, art in arts:
        out = io.BytesIO()
        # Few colors each, so a palette says the same in far fewer bytes.
        art.convert("P", palette=Image.ADAPTIVE, colors=len(art.getcolors(N * N))).save(out, "PNG", optimize=True)
        lines.append(f'\t{name}: "data:image/png;base64,{base64.b64encode(out.getvalue()).decode()}",')
    (ROOT / "ui/icons.ts").write_text("\n".join([*lines, "};", ""]))


def contact_sheet(arts, path):
    font = ImageFont.truetype("/System/Library/Fonts/Menlo.ttc", 24)
    cols, cw, ch = 4, 400, 340
    sheet = Image.new("RGB", (cols * cw, ch * ((len(ICONS) + cols - 1) // cols)), "#77757f")
    draw = ImageDraw.Draw(sheet)
    for at, ((_, art), (_, label, _make)) in enumerate(zip(arts, ICONS)):
        x, y = (at % cols) * cw, (at // cols) * ch
        draw.text((x + 24, y + 14), f"{at + 1:>2}  {label}", font=font, fill="#ffffff")
        for size, dx, dy in ((256, 24, 56), (64, 304, 56), (32, 320, 140), (16, 328, 192)):
            tile = rounded(art, size)
            sheet.paste(tile, (x + dx, y + dy), tile)
    sheet.save(path)


def main():
    arts = []
    for at, (name, _, make) in enumerate(ICONS):
        g = make()
        art = pixels(g)
        arts.append((name, art))
        if at == 0:
            defaults(art, g)
        else:
            alternate(name, art)
    module(arts)
    if sys.argv[1:2] == ["--sheet"]:
        contact_sheet(arts, sys.argv[2])


if __name__ == "__main__":
    main()
