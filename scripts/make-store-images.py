#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Draws the store images in fastlane/metadata/android/en-US/images
(icon, feature graphic, TV banner) in the style of the app icon: a blue
ring on the app's dark background. Needs Pillow and the Inter font."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

BG = (16, 20, 24)
RING = (90, 176, 255)
TEXT = (232, 237, 242)
DIM = (154, 167, 180)
FONT = "/usr/share/fonts/opentype/inter/Inter-Bold.otf"
FONT_REG = "/usr/share/fonts/opentype/inter/Inter-Regular.otf"
OUT = Path(__file__).resolve().parent.parent / "fastlane/metadata/android/en-US/images"


def ring(d, cx, cy, r, width):
    d.ellipse((cx - r, cy - r, cx + r, cy + r), outline=RING, width=width)


def icon(size=512):
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, size - 1, size - 1), radius=size // 5, fill=BG)
    ring(d, size // 2, size // 2, int(size * 0.3), int(size * 0.11))
    return im


def wide(w, h, subtitle):
    im = Image.new("RGB", (w, h), BG)
    d = ImageDraw.Draw(im)
    r = int(h * 0.2)
    title = ImageFont.truetype(FONT, int(h * 0.2))
    sub = ImageFont.truetype(FONT_REG, int(h * 0.075))
    tw = d.textlength("Flexwormhole", font=title)
    gap = int(h * 0.1)
    total = 2 * r + gap + tw
    x0 = (w - total) / 2
    cy = h * 0.45
    ring(d, int(x0 + r), int(cy), r, int(r * 0.36))
    d.text((x0 + 2 * r + gap, cy), "Flexwormhole", font=title, fill=TEXT, anchor="lm")
    if subtitle:
        d.text((w / 2, h * 0.8), subtitle, font=sub, fill=DIM, anchor="mm")
    return im


OUT.mkdir(parents=True, exist_ok=True)
icon().save(OUT / "icon.png")
wide(1024, 500, "Magic Wormhole for TV boxes and phones").save(OUT / "featureGraphic.png")
wide(1280, 720, "").save(OUT / "tvBanner.png")
