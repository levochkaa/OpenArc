#!/usr/bin/env python3
"""Writes the Android app's launcher icons as vector drawables, from the iOS icons' own shapes and colors.

Each icon in Sources/BrowseriOS/AppIcon*.icon becomes an adaptive icon: its fill is the background, its mark the
foreground, and all share one single-color layer for the launcher's themed icons. Also writes the widget's small logo and
glyphs. Run it after make_icons.py changes an icon.

    script/app_icon/make_android_icons.py
"""

import json
import pathlib
import re
import sys
import xml.etree.ElementTree as ElementTree

ROOT = pathlib.Path(__file__).resolve().parents[2]
SOURCES = ROOT / "Sources/BrowseriOS"
ICONS = ROOT / "Android/browser/src/main/res"
WIDGET = ROOT / "Android/ui/src/main/res/drawable"
SYMBOLS = ROOT / "Desktop/openarc-shell/assets/symbols/symbols.txt"
SVG = "{http://www.w3.org/2000/svg}"

# Android shows the middle 72 dp of a 108 dp layer; the iOS canvas fills that middle.
CANVAS, LAYER = 1024, 1536
MARGIN = (LAYER - CANVAS) / 2
NAMES = ["Original", "Candy", "Neon", "Hologram", "Sunset", "Sticker", "Monochrome", "HologramMonochrome"]
# iOS lights the mark itself. These stand in for its glow and shadow: (width, opacity) of soft strokes under the mark.
GLOW = [(110, 0.05), (80, 0.08), (54, 0.13)]
SHADOW = [(136, 0.02), (124, 0.03), (112, 0.05)]
NOTE = "<!-- Written by script/app_icon/make_android_icons.py. -->"


def number(value):
    return f"{value:.2f}".rstrip("0").rstrip(".")


def color(value, opacity=1.0):
    return f"#{round(float(opacity) * 255):02X}{value.lstrip('#').upper()}"


def box(data):
    """The path's bounding box: the mark's curves stay inside their end points and the tops given here."""
    points = [(0.0, 0.0)]
    corners = []
    for command, arguments in re.findall(r"([MLCQZ])([^MLCQZ]*)", data):
        values = [float(v) for v in re.findall(r"-?[\d.]+", arguments)]
        pairs = list(zip(values[::2], values[1::2]))
        if command in "CQ":
            controls = [points[-1], *pairs]
            for step in range(21):
                t, line = step / 20, controls
                while len(line) > 1:
                    line = [tuple(a + (b - a) * t for a, b in zip(p, q)) for p, q in zip(line, line[1:])]
                corners.append(line[0])
        corners += pairs[-1:]
        points += pairs[-1:]
    xs, ys = zip(*corners)
    return min(xs), min(ys), max(xs), max(ys)


def gradient(attribute, stops, start, end):
    items = "".join(f'<item android:offset="{number(o)}" android:color="{c}" />' for o, c in stops)
    return (
        f'<aapt:attr name="android:{attribute}"><gradient android:type="linear" '
        f'android:startX="{number(start[0])}" android:startY="{number(start[1])}" '
        f'android:endX="{number(end[0])}" android:endY="{number(end[1])}">{items}</gradient></aapt:attr>'
    )


def shape(data, fill=None, stroke=None, width=0):
    """`fill` is a color, or a gradient's (stops, start, end)."""
    attributes = f'android:pathData="{data}"'
    if stroke:
        attributes += (
            f' android:strokeColor="{stroke}" android:strokeWidth="{number(width)}" android:strokeLineJoin="round"'
        )
    if isinstance(fill, tuple):
        return f"<path {attributes}>{gradient('fillColor', *fill)}</path>"
    return f"<path {attributes}" + (f' android:fillColor="{fill}"' if fill else "") + " />"


def vector(content, side, size):
    return (
        f'{NOTE}\n<vector xmlns:android="http://schemas.android.com/apk/res/android" '
        'xmlns:aapt="http://schemas.android.com/aapt" '
        f'android:width="{size}dp" android:height="{size}dp" '
        f'android:viewportWidth="{side}" android:viewportHeight="{side}">\n    ' + "\n    ".join(content) + "\n</vector>\n"
    )


def group(content, x, y, scale):
    return [
        f'<group android:translateX="{number(x)}" android:translateY="{number(y)}" '
        f'android:scaleX="{scale:.5f}" android:scaleY="{scale:.5f}">',
        *content,
        "</group>",
    ]


class Layer:
    """One SVG of an iOS icon, as vector drawable paths."""

    def __init__(self, path):
        root = ElementTree.parse(path).getroot()
        self.gradients = {g.get("id"): g for g in root.iter(SVG + "linearGradient")}
        self.paths = [p for p in root.iter(SVG + "path")]
        self.rects = [r for r in root.iter(SVG + "rect")]
        mark = root.find(SVG + "g")
        self.transform = mark is not None and tuple(map(float, re.findall(r"-?[\d.]+", mark.get("transform"))))

    def paint(self, value, bounds, opacity=1.0):
        if not value or value == "none":
            return None
        if not value.startswith("url"):
            return color(value, opacity)
        found = self.gradients[value[5:-1]]
        left, top, right, bottom = bounds
        at = lambda x, y: (left + (right - left) * float(found.get(x)), top + (bottom - top) * float(found.get(y)))
        stops = [(float(s.get("offset")), color(s.get("stop-color"), s.get("stop-opacity", 1))) for s in found]
        return stops, at("x1", "y1"), at("x2", "y2")

    def mark(self):
        return [
            shape(
                p.get("d"),
                self.paint(p.get("fill"), box(p.get("d")), p.get("fill-opacity", 1)),
                self.paint(p.get("stroke"), None),
                float(p.get("stroke-width", 0)),
            )
            for p in self.paths
        ]

    def backdrop(self):
        """Rectangles of the iOS canvas, run out over the layer's edges, where a launcher may look while it moves."""
        found = []
        for rect in self.rects:
            height = float(rect.get("height"))
            bounds = (MARGIN, MARGIN, MARGIN + CANVAS, MARGIN + height)
            bottom = LAYER if height == CANVAS else MARGIN + height
            found.append(shape(f"M0,0h{LAYER}v{number(bottom)}h-{LAYER}z", self.paint(rect.get("fill"), bounds)))
        return found


def fill(document):
    """The icon's fill in the light look."""
    value = document["fill-specializations"][0]["value"]
    rgb = lambda text: "#" + "".join(f"{round(float(c) * 255):02X}" for c in text.split(":")[1].split(",")[:3])
    area = f"M0,0h{LAYER}v{LAYER}h-{LAYER}z"
    if "solid" in value:
        return shape(area, color(rgb(value["solid"])))
    if "automatic-gradient" in value:
        colors, points = ["#FFFFFF", rgb(value["automatic-gradient"])], ((0.5, 0), (0.5, 1))
    else:
        turn = value["orientation"]
        colors = [rgb(c) for c in value["linear-gradient"]]
        points = tuple((turn[k]["x"], turn[k]["y"]) for k in ("start", "stop"))
    start, end = (tuple(MARGIN + CANVAS * v for v in p) for p in points)
    return shape(area, ([(0, color(colors[0])), (1, color(colors[1]))], start, end))


def read(name):
    """An iOS icon as (background, the mark's paths, the mark's transform)."""
    folder = SOURCES / ("AppIcon.icon" if name == "Original" else f"AppIcon-{name}.icon")
    document = json.loads((folder / "icon.json").read_text())
    layers = {p.stem: Layer(p) for p in (folder / "Assets").glob("*.svg")}
    background = layers["hologram"].backdrop() if "hologram" in layers else [fill(document)]
    marks = [layers[n] for n in ("outline", "body", "line", "leg", "arch", "mark") if n in layers]
    under = []
    if name in ("Neon", "Sunset"):
        for part in ("leg", "arch"):
            path = layers[part].paths[0]
            tint = path.get("stroke") or layers[part].gradients[part][1].get("stop-color")
            under += [shape(path.get("d"), stroke=color(tint, o), width=w) for w, o in GLOW]
    elif "outline" in layers:
        # The outline is as light as the background, and shows by its shadow.
        shadow = [shape(p.get("d"), stroke=color("#1B1F4A", o), width=w) for w, o in SHADOW for p in layers["outline"].paths]
        under = ['<group android:translateY="10">', *shadow, "</group>"]
    return background, under + [path for layer in marks for path in layer.mark()], marks[0].transform


def snake(name):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text('<?xml version="1.0" encoding="utf-8"?>\n' + text)


def main():
    for name in NAMES:
        background, mark, (x, y, scale) = read(name)
        key = f"app_icon_{snake(name)}"
        write(ICONS / f"drawable/{key}_background.xml", vector(background, LAYER, 108))
        write(ICONS / f"drawable/{key}_foreground.xml", vector(group(mark, x + MARGIN, y + MARGIN, scale), LAYER, 108))
        write(
            ICONS / f"mipmap-anydpi/{key}.xml",
            f'{NOTE}\n<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
            f'    <background android:drawable="@drawable/{key}_background" />\n'
            f'    <foreground android:drawable="@drawable/{key}_foreground" />\n'
            '    <monochrome android:drawable="@drawable/app_icon_themed" />\n'
            "</adaptive-icon>\n",
        )
        if name == "Monochrome":
            write(ICONS / "drawable/app_icon_themed.xml", vector(group(mark, x + MARGIN, y + MARGIN, scale), LAYER, 108))
        if name == "Original":
            corner = CANVAS * 7 / 30
            side = CANVAS - 2 * corner
            clip = f"M{number(corner)},0h{number(side)}"
            for dx, dy, rest in ((1, 1, f"v{number(side)}"), (-1, 1, f"h-{number(side)}"), (-1, -1, f"v-{number(side)}"), (1, -1, "")):
                clip += f"a{number(corner)},{number(corner)} 0 0 1 {number(dx * corner)},{number(dy * corner)}{rest}"
            logo = [f'<clip-path android:pathData="{clip}z" />']
            logo += group(background, -MARGIN, -MARGIN, 1) + group(mark, x, y, scale)
            write(WIDGET / "widget_logo.xml", vector(logo, CANVAS, 30))
    glyphs = {line.split("\t", 1)[0]: line.split("\t") for line in SYMBOLS.read_text().splitlines()}
    for symbol, file in (("mic.fill", "widget_microphone"), ("plus", "widget_plus")):
        fields = glyphs[symbol]
        paths = re.findall(r'\bd="([^"]+)"', fields[3])
        filled = fields[1] == "f"
        cap = ' android:strokeLineCap="round"'
        content = [
            shape(p, "#FF000000") if filled else shape(p, stroke="#FF000000", width=1.95).replace(" />", cap + " />")
            for p in paths
        ]
        write(WIDGET / f"{file}.xml", vector(content, 24, 20))


if __name__ == "__main__":
    sys.exit(main())
