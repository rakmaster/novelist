"""Draw Wordmill's windmill-wheel icon.

Writes, into the directory given as the only argument:
  Wordmill.icon/        an Icon Composer document (macOS 26 glass icon)
  flat.svg              the same artwork as a classic rounded-square icon
Run scripts/build-icon.sh rather than this directly.
"""

import json
import math
import os
import shutil
import sys

C = 512.0
CREAM = "#F4EEE2"
INK = "#2B2622"
RUST_TOP, RUST_DEEP = "#B9573A", "#843722"
TILT = 12  # degrees the wheel is turned from a plain X


def rot(x, y, a):
    r = math.radians(a)
    return (C + x * math.cos(r) - y * math.sin(r), C + x * math.sin(r) + y * math.cos(r))


def quad(x0, y0, x1, y1, a):
    """A rectangle in sail coordinates (x along the arm, y across it), as path data."""
    pts = [rot(x0, y0, a), rot(x1, y0, a), rot(x1, y1, a), rot(x0, y1, a)]
    return "M" + " L".join(f"{x:.1f},{y:.1f}" for x, y in pts) + " Z"


def sail(a):
    """One arm: the stock, and a lattice sail on its trailing side. The lattice is
    open, so the background (or the glass behind) shows through it."""
    r0, r1 = 118, 440  # the sail runs along the arm from r0 to r1
    half, w = 17, 150  # half the stock's width; the sail's width
    rows, cols, gap = 5, 2, 12
    d = [quad(40, -half, r1 + 22, half, a)]
    cell_l = (r1 - r0 - gap * (rows - 1)) / rows
    cell_w = (w - gap * (cols - 1)) / cols
    for i in range(rows):
        for j in range(cols):
            x = r0 + i * (cell_l + gap)
            y = half + j * (cell_w + gap)
            d.append(quad(x, y, x + cell_l, y + cell_w, a))
    return " ".join(d)


def sails():
    return f'<path fill="{CREAM}" d="{" ".join(sail(45 + 90 * k + TILT) for k in range(4))}"/>'


def hub():
    return f'<circle cx="{C}" cy="{C}" r="72" fill="{INK}"/><circle cx="{C}" cy="{C}" r="24" fill="{CREAM}"/>'


def svg(body):
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">\n'
        f"{body}\n</svg>\n"
    )


def scaled(body, s):
    return f'<g transform="translate({C} {C}) scale({s}) translate({-C} {-C})">{body}</g>'


def srgb(hex_):
    r, g, b = (int(hex_[i : i + 2], 16) / 255 for i in (1, 3, 5))
    return f"srgb:{r:.5f},{g:.5f},{b:.5f},1.00000"


def main(out):
    os.makedirs(out, exist_ok=True)

    # Older macOS: Apple's grid puts an 824-pt rounded square in the 1024 canvas.
    flat = (
        '<defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="{RUST_TOP}"/><stop offset="1" stop-color="{RUST_DEEP}"/>'
        "</linearGradient></defs>"
        '<rect x="100" y="100" width="824" height="824" rx="185" fill="url(#bg)"/>'
        + scaled(sails() + hub(), 0.8)
    )
    with open(f"{out}/flat.svg", "w") as f:
        f.write(svg(flat))

    # macOS 26: the canvas is the whole icon, so the wheel is drawn a little smaller
    # than the canvas, and the sails and hub are separate glass layers.
    doc = f"{out}/Wordmill.icon"
    shutil.rmtree(doc, ignore_errors=True)
    os.makedirs(f"{doc}/Assets")
    for name, body in (("sails", sails()), ("hub", hub())):
        with open(f"{doc}/Assets/{name}.svg", "w") as f:
            f.write(svg(scaled(body, 0.86)))
    layer = lambda name: {"image-name": f"{name}.svg", "name": name, "glass": True}
    group = lambda name: {
        "layers": [layer(name)],
        "shadow": {"kind": "neutral", "opacity": 0.5},
        "translucency": {"enabled": True, "value": 0.4},
    }
    icon = {
        "fill": {
            "linear-gradient": [srgb(RUST_TOP), srgb(RUST_DEEP)],
            "orientation": {"start": {"x": 0.5, "y": 0}, "stop": {"x": 0.5, "y": 1}},
        },
        "groups": [group("hub"), group("sails")],  # front to back
        "supported-platforms": {"squares": ["macOS"]},
    }
    with open(f"{doc}/icon.json", "w") as f:
        json.dump(icon, f, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main(sys.argv[1])
