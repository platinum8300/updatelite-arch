#!/usr/bin/env python3
"""Turns the screens written by `cargo run --example shots` into pictures.

Usage: tools/shot.py FOLDER [FONT.ttf BOLD.ttf]
"""

import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

SIZE = 20
BACK = "#0b0812"
FONTS = "/usr/share/fonts/TTF/HackNerdFont-Regular.ttf", "/usr/share/fonts/TTF/HackNerdFont-Bold.ttf"


def main():
    folder = Path(sys.argv[1])
    regular, bold = (ImageFont.truetype(f, SIZE) for f in (sys.argv[2:4] or FONTS))
    w = round(regular.getlength("M"))
    ascent, descent = regular.getmetrics()
    h = ascent + descent
    for path in sorted(folder.glob("*.json")):
        shot = json.loads(path.read_text())
        img = Image.new("RGB", (shot["w"] * w + 24, shot["h"] * h + 24), BACK)
        draw = ImageDraw.Draw(img)
        for i, (text, fg, bg, strong) in enumerate(shot["cells"]):
            x, y = 12 + i % shot["w"] * w, 12 + i // shot["w"] * h
            if bg:
                draw.rectangle((x, y, x + w - 1, y + h - 1), fill=bg)
            if text == "█":
                draw.rectangle((x, y, x + w - 1, y + h - 1), fill=fg or "#e8d8ff")
            elif text.strip():
                draw.text((x, y), text, font=bold if strong else regular, fill=fg or "#e8d8ff")
        img.save(path.with_suffix(".png"))


main()
