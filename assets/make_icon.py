"""Draws the application icon: a screen with ambient light glowing around it.

Writes icon.ico and icon.png next to this file. Needs Pillow.
"""

import io
import struct
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
BACKGROUND = (15, 16, 26)
SCREEN = (10, 11, 18)
# Light colours behind the four edges of the screen.
LEFT = (255, 40, 120)
TOP = (0, 215, 255)
RIGHT = (110, 70, 255)
BOTTOM = (255, 165, 20)


def draw(size):
    scale = max(8, 1024 // size)
    s = size * scale
    small = size <= 32

    # Small sizes need a bigger screen to stay readable.
    w, h = (0.72, 0.50) if small else (0.62, 0.42)
    border = max(0.028 * s, 1.25 * scale)
    left, top = (1 - w) / 2 * s, (1 - h) / 2 * s
    right, bottom = s - left, s - top

    glow = Image.new("RGB", (s, s), (0, 0, 0))
    spread = 0.13 * s
    for colour, box in [
        (LEFT, (left - spread, top, left + spread * 0.6, bottom)),
        (RIGHT, (right - spread * 0.6, top, right + spread, bottom)),
        (TOP, (left + spread * 0.4, top - spread, right - spread * 0.4, top + spread * 0.6)),
        (BOTTOM, (left + spread * 0.4, bottom - spread * 0.6, right - spread * 0.4, bottom + spread)),
    ]:
        layer = Image.new("RGB", (s, s), (0, 0, 0))
        ImageDraw.Draw(layer).ellipse(box, fill=colour)
        layer = layer.filter(ImageFilter.GaussianBlur(0.075 * s))
        glow = ImageChops.screen(glow, layer)
    # A second, tighter pass makes the colours stronger close to the screen.
    glow = ImageChops.screen(glow, glow.point(lambda v: v // 2))
    icon = ImageChops.screen(Image.new("RGB", (s, s), BACKGROUND), glow)

    # Screen with a bezel that picks up the colours from left to right.
    stops = [LEFT, TOP, RIGHT]
    ramp = Image.new("RGB", (len(stops), 1))
    ramp.putdata(stops)
    bezel = ramp.resize((int(right - left), int(bottom - top)), Image.BILINEAR)
    bezel = ImageChops.screen(bezel, Image.new("RGB", bezel.size, (90, 90, 90)))
    mask = Image.new("L", bezel.size, 0)
    radius = 0.055 * s
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, *bezel.size), radius, fill=255)
    icon.paste(bezel, (int(left), int(top)), mask)

    pen = ImageDraw.Draw(icon)
    pen.rounded_rectangle(
        (left + border, top + border, right - border, bottom - border),
        max(radius - border, 1),
        fill=SCREEN,
    )

    # Play symbol, shifted a little so that it looks centred.
    r = (0.150 if small else 0.115) * s
    cx, cy = s / 2 + r * 0.12, s / 2
    pen.polygon([(cx - r * 0.72, cy - r), (cx - r * 0.72, cy + r), (cx + r, cy)], fill=(255, 255, 255))

    alpha = Image.new("L", (s, s), 0)
    ImageDraw.Draw(alpha).rounded_rectangle((0, 0, s - 1, s - 1), 0.22 * s, fill=255)
    icon.putalpha(alpha)
    return icon.resize((size, size), Image.LANCZOS)


def write_ico(path, images):
    """One PNG per size, each drawn for that size instead of scaled down."""
    blobs = []
    for image in images:
        data = io.BytesIO()
        image.save(data, "PNG")
        blobs.append(data.getvalue())
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = len(header) + 16 * len(images)
    entries = b""
    for image, blob in zip(images, blobs):
        side = image.width % 256
        entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    path.write_bytes(header + entries + b"".join(blobs))


if __name__ == "__main__":
    here = Path(__file__).resolve().parent
    images = [draw(size) for size in SIZES]
    write_ico(here / "icon.ico", images)
    images[-1].save(here / "icon.png")
