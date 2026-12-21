#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Regenerates Android launcher and iOS AppIcon assets from packaging/icon.svg.
# Needs Python 3 with Pillow (PIL); generated assets are committed, so this only
# needs to run when the source artwork changes.
import json
import re
from pathlib import Path
from xml.etree import ElementTree as ET

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SVG = ROOT / "packaging/icon.svg"
ANDROID_RES = ROOT / "android/app/src/main/res"
IOS_ICONSET = ROOT / "ios/Sources/Assets.xcassets/AppIcon.appiconset"

SVG_NS = "{http://www.w3.org/2000/svg}"
MASTER = 2048
VIEWBOX = 1024


def read_accent():
    for line in (ROOT / "app.env").read_text().splitlines():
        if line.startswith("APP_ACCENT="):
            return line.split("=", 1)[1].strip().strip('"')
    raise SystemExit("APP_ACCENT missing from app.env")


def parse_path(d):
    tokens = re.findall(r"[MLHVCQZ]|-?\d+(?:\.\d+)?", d)
    points = []
    current = []
    x = y = 0.0
    i = 0
    cmd = None

    def cubic(p0, p1, p2, p3, steps=32):
        for step in range(1, steps + 1):
            t = step / steps
            u = 1 - t
            px = u**3 * p0[0] + 3 * u**2 * t * p1[0] + 3 * u * t**2 * p2[0] + t**3 * p3[0]
            py = u**3 * p0[1] + 3 * u**2 * t * p1[1] + 3 * u * t**2 * p2[1] + t**3 * p3[1]
            current.append((px, py))

    while i < len(tokens):
        if tokens[i] in "MLHVCQZ":
            cmd = tokens[i]
            i += 1
            if cmd == "Z":
                if current:
                    points.append(current)
                    current = []
                continue
        if cmd == "M":
            if current:
                points.append(current)
            x, y = float(tokens[i]), float(tokens[i + 1])
            i += 2
            current = [(x, y)]
            cmd = "L"
        elif cmd == "L":
            x, y = float(tokens[i]), float(tokens[i + 1])
            i += 2
            current.append((x, y))
        elif cmd == "H":
            x = float(tokens[i])
            i += 1
            current.append((x, y))
        elif cmd == "V":
            y = float(tokens[i])
            i += 1
            current.append((x, y))
        elif cmd == "C":
            p1 = (float(tokens[i]), float(tokens[i + 1]))
            p2 = (float(tokens[i + 2]), float(tokens[i + 3]))
            p3 = (float(tokens[i + 4]), float(tokens[i + 5]))
            i += 6
            cubic((x, y), p1, p2, p3)
            x, y = p3
        elif cmd == "Q":
            q = (float(tokens[i]), float(tokens[i + 1]))
            p = (float(tokens[i + 2]), float(tokens[i + 3]))
            i += 4
            for step in range(1, 33):
                t = step / 32
                u = 1 - t
                current.append(
                    (
                        u * u * x + 2 * u * t * q[0] + t * t * p[0],
                        u * u * y + 2 * u * t * q[1] + t * t * p[1],
                    )
                )
            x, y = p
        else:
            raise SystemExit(f"unsupported SVG path command: {cmd}")
    if current:
        points.append(current)
    return points


def render_svg(skip_background=False, flatten_accent=None):
    root = ET.parse(SVG).getroot()
    if flatten_accent:
        image = Image.new("RGBA", (MASTER, MASTER), flatten_accent)
    else:
        image = Image.new("RGBA", (MASTER, MASTER), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    scale = MASTER / VIEWBOX

    def color(value):
        if value is None or value == "none":
            return None
        if value.startswith("#"):
            return value
        return {"white": "#ffffff", "black": "#000000"}.get(value, value)

    def draw_element(element, inherited_fill=None):
        tag = element.tag.replace(SVG_NS, "")
        fill = color(element.attrib.get("fill", inherited_fill))
        if tag == "g":
            for child in element:
                draw_element(child, fill)
            return
        if skip_background and element.attrib.get("id") == "background":
            return
        if fill is None:
            return
        if tag == "rect":
            x = float(element.attrib.get("x", 0)) * scale
            y = float(element.attrib.get("y", 0)) * scale
            w = float(element.attrib["width"]) * scale
            h = float(element.attrib["height"]) * scale
            rx = float(element.attrib.get("rx", 0)) * scale
            if rx > 0:
                draw.rounded_rectangle((x, y, x + w, y + h), radius=rx, fill=fill)
            else:
                draw.rectangle((x, y, x + w, y + h), fill=fill)
        elif tag == "circle":
            cx = float(element.attrib["cx"]) * scale
            cy = float(element.attrib["cy"]) * scale
            r = float(element.attrib["r"]) * scale
            draw.ellipse((cx - r, cy - r, cx + r, cy + r), fill=fill)
        elif tag == "path":
            for polygon in parse_path(element.attrib["d"]):
                scaled = [(x * scale, y * scale) for x, y in polygon]
                draw.polygon(scaled, fill=fill)

    for child in root:
        draw_element(child)
    return image


def resize(image, size, opaque=False):
    resized = image.resize((size, size), Image.Resampling.LANCZOS)
    return resized.convert("RGB") if opaque else resized


def write_android(full, foreground, accent):
    densities = {
        "mdpi": 1,
        "hdpi": 1.5,
        "xhdpi": 2,
        "xxhdpi": 3,
        "xxxhdpi": 4,
    }
    for name, factor in densities.items():
        folder = ANDROID_RES / f"mipmap-{name}"
        folder.mkdir(parents=True, exist_ok=True)
        resize(full, round(48 * factor)).save(folder / "ic_launcher.png")
        resize(foreground, round(108 * factor)).save(folder / "ic_launcher_foreground.png")

    values = ANDROID_RES / "values"
    values.mkdir(parents=True, exist_ok=True)
    (values / "colors.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<resources>\n"
        f'    <color name="ic_launcher_background">{accent}</color>\n'
        "</resources>\n"
    )

    adaptive = ANDROID_RES / "mipmap-anydpi-v26"
    adaptive.mkdir(parents=True, exist_ok=True)
    (adaptive / "ic_launcher.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
        '    <background android:drawable="@color/ic_launcher_background" />\n'
        '    <foreground android:drawable="@mipmap/ic_launcher_foreground" />\n'
        "</adaptive-icon>\n"
    )


def write_ios(full_flat):
    IOS_ICONSET.mkdir(parents=True, exist_ok=True)
    (IOS_ICONSET.parent / "Contents.json").write_text(
        json.dumps({"info": {"author": "xcode", "version": 1}}, indent=2) + "\n"
    )
    entries = [
        ("iphone", "20x20", "2x", 40, "AppIcon-20@2x-iphone.png"),
        ("iphone", "20x20", "3x", 60, "AppIcon-20@3x-iphone.png"),
        ("iphone", "29x29", "2x", 58, "AppIcon-29@2x-iphone.png"),
        ("iphone", "29x29", "3x", 87, "AppIcon-29@3x-iphone.png"),
        ("iphone", "40x40", "2x", 80, "AppIcon-40@2x-iphone.png"),
        ("iphone", "40x40", "3x", 120, "AppIcon-40@3x-iphone.png"),
        ("iphone", "60x60", "2x", 120, "AppIcon-60@2x-iphone.png"),
        ("iphone", "60x60", "3x", 180, "AppIcon-60@3x-iphone.png"),
        ("ipad", "20x20", "1x", 20, "AppIcon-20-ipad.png"),
        ("ipad", "20x20", "2x", 40, "AppIcon-20@2x-ipad.png"),
        ("ipad", "29x29", "1x", 29, "AppIcon-29-ipad.png"),
        ("ipad", "29x29", "2x", 58, "AppIcon-29@2x-ipad.png"),
        ("ipad", "40x40", "1x", 40, "AppIcon-40-ipad.png"),
        ("ipad", "40x40", "2x", 80, "AppIcon-40@2x-ipad.png"),
        ("ipad", "76x76", "1x", 76, "AppIcon-76-ipad.png"),
        ("ipad", "76x76", "2x", 152, "AppIcon-76@2x-ipad.png"),
        ("ipad", "83.5x83.5", "2x", 167, "AppIcon-83.5@2x-ipad.png"),
        ("ios-marketing", "1024x1024", "1x", 1024, "AppIcon-1024.png"),
    ]
    images = []
    for idiom, size, scale, pixels, filename in entries:
        resize(full_flat, pixels, opaque=True).save(IOS_ICONSET / filename)
        images.append(
            {
                "filename": filename,
                "idiom": idiom,
                "scale": scale,
                "size": size,
            }
        )
    contents = {
        "images": images,
        "info": {"author": "xcode", "version": 1},
    }
    (IOS_ICONSET / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n")


def main():
    accent = read_accent()
    full = render_svg()
    foreground = render_svg(skip_background=True)
    full_flat = render_svg(flatten_accent=accent)
    write_android(full, foreground, accent)
    write_ios(full_flat)
    print("Generated Android and iOS launcher assets from packaging/icon.svg.")


if __name__ == "__main__":
    main()
