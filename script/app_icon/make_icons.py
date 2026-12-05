#!/usr/bin/env python3
"""Draws OpenArc's app icons from the mark in mark.py.

Writes the bundle icon set (the Original colors), one 1024 px PNG for each
icon the Mac's Settings offers, every iOS icon, the primary and the
alternates, in Icon Composer's format with its pictures for the icon picker
and the widget, and the website's favicon. Needs `rsvg-convert` (Homebrew
librsvg) and Xcode's Icon Composer, whose `ictool` draws the pictures.

    script/app_icon/make_icons.py
"""

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import mark  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[2]
ICON_SET = ROOT / "Sources/Browser/Assets.xcassets/AppIcon.appiconset"
RESOURCES = ROOT / "Sources/Browser/Resources"
IOS_ASSETS = ROOT / "Sources/BrowseriOS/Assets.xcassets"
WIDGET_ASSETS = ROOT / "Sources/OpenArcWidgets/Assets.xcassets"
FAVICON = ROOT / "Website/public/favicon.svg"

# macOS icon grid: a 824 px body with a 100 px margin on a 1024 px canvas.
CANVAS, BODY, MARGIN, RADIUS = 1024, 824, 100, 185
MARK_WIDTH = 680
# A sticker's outline takes room, so its mark is drawn wider.
STICKER_WIDTH = 700
# The iOS icon's mark inside the system's rounded square, and the width of
# the white sticker outline around it, in the mark's own units.
IOS_MARK_WIDTH = 640
IOS_OUTLINE = 100


def mark_transform(width=MARK_WIDTH):
    scale = width / mark.WIDTH
    height = mark.HEIGHT * scale
    x = (CANVAS - width) / 2
    # The mark's weight sits low; lift it a little above the true center.
    y = (CANVAS - height) / 2 - 12
    return f"translate({x:.2f},{y:.2f}) scale({scale:.5f})"


def gradient(gid, stops, x1=0, y1=0, x2=0, y2=1):
    stop_tags = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in stops)
    return (
        f'<linearGradient id="{gid}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">{stop_tags}</linearGradient>'
    )


def body(fill, stroke="#000000", stroke_opacity=0.08):
    return (
        f'<rect x="{MARGIN}" y="{MARGIN}" width="{BODY}" height="{BODY}" rx="{RADIUS}" fill="{fill}" '
        f'filter="url(#body-shadow)"/>'
        f'<rect x="{MARGIN + 1}" y="{MARGIN + 1}" width="{BODY - 2}" height="{BODY - 2}" rx="{RADIUS - 1}" '
        f'fill="none" stroke="{stroke}" stroke-opacity="{stroke_opacity}" stroke-width="2"/>'
    )


BODY_SHADOW = (
    '<filter id="body-shadow" x="-10%" y="-10%" width="120%" height="125%">'
    '<feDropShadow dx="0" dy="10" stdDeviation="10" flood-color="#000" flood-opacity="0.3"/></filter>'
)


def sticker_mark(leg_fill, arch_fill, outline, rim_color, rim_opacity, width=STICKER_WIDTH):
    """The mark as a sticker: a white outline around both shapes, a faint rim
    around their outline, and a soft shadow under it all."""
    rim = (
        '<filter id="sticker" x="-20%" y="-20%" width="140%" height="160%">'
        '<feMorphology in="SourceAlpha" operator="dilate" radius="4" result="grown"/>'
        f'<feFlood flood-color="{rim_color}" flood-opacity="{rim_opacity}"/>'
        '<feComposite in2="grown" operator="in" result="rim"/>'
        '<feGaussianBlur in="SourceAlpha" stdDeviation="20" result="blur"/>'
        '<feOffset in="blur" dy="16" result="drop"/>'
        '<feFlood flood-color="#1B1F4A" flood-opacity="0.16"/>'
        '<feComposite in2="drop" operator="in" result="shadow"/>'
        '<feMerge><feMergeNode in="shadow"/><feMergeNode in="rim"/><feMergeNode in="SourceGraphic"/></feMerge>'
        "</filter>"
    )
    line = f'fill="#FFFFFF" stroke="#FFFFFF" stroke-width="{outline}" stroke-linejoin="round"'
    group = (
        f'<g transform="{mark_transform(width)}" filter="url(#sticker)">'
        f'<path d="{mark.leg()}" {line}/><path d="{mark.arch()}" {line}/>'
        f'<path d="{mark.leg()}" fill="{leg_fill}"/><path d="{mark.arch()}" fill="{arch_fill}"/></g>'
    )
    return rim, group


def shapes(leg, arch, extra=""):
    return f'<g transform="{mark_transform()}">{extra}<path d="{mark.leg()}" {leg}/><path d="{mark.arch()}" {arch}/></g>'


def svg(defs, content):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{CANVAS}" height="{CANVAS}" '
        f'viewBox="0 0 {CANVAS} {CANVAS}"><defs>{BODY_SHADOW}{defs}</defs>{content}</svg>'
    )


def glow(fid, color, deviation, opacity):
    return (
        f'<filter id="{fid}" x="-30%" y="-30%" width="160%" height="160%">'
        f'<feGaussianBlur in="SourceAlpha" stdDeviation="{deviation}" result="blur"/>'
        f'<feFlood flood-color="{color}" flood-opacity="{opacity}"/>'
        '<feComposite in2="blur" operator="in" result="glow"/>'
        '<feMerge><feMergeNode in="glow"/><feMergeNode in="SourceGraphic"/></feMerge></filter>'
    )


def soft_shadow(fid, color, opacity, dy=14, deviation=16):
    return (
        f'<filter id="{fid}" x="-30%" y="-30%" width="160%" height="170%">'
        f'<feDropShadow dx="0" dy="{dy}" stdDeviation="{deviation}" flood-color="{color}" '
        f'flood-opacity="{opacity}"/></filter>'
    )


def original(outline=58):
    rim, group = sticker_mark("url(#leg)", "url(#arch)", outline, "#6E7487", 0.3)
    defs = (
        gradient("bg", [(0, "#FFFFFF"), (1, "#F7F8FB")])
        + gradient("leg", [(0, "#5B6CFF"), (1, "#1B26A8")], 0.2, 0, 0.6, 1)
        + gradient("arch", [(0, "#FF8A98"), (0.55, "#F2475F"), (1, "#C92A47")], 0.1, 0, 0.9, 1)
        + rim
    )
    return svg(defs, body("url(#bg)") + group)


def candy():
    defs = (
        gradient("bg", [(0, "#FBE3EC"), (1, "#E7D2F3")])
        + gradient("leg", [(0, "#8EA0FF"), (1, "#5B5FEF")])
        + gradient("arch", [(0, "#FFB0BE"), (1, "#F2648C")], 0, 0, 1, 1)
        + glow("halo", "#FFFFFF", 10, 0.9)
    )
    outline = 'stroke="#FFFFFF" stroke-width="22" stroke-linejoin="round"'
    content = body("url(#bg)", "#FFFFFF", 0.5) + shapes(
        f'fill="url(#leg)" {outline} paint-order="stroke" filter="url(#halo)"',
        f'fill="url(#arch)" {outline} paint-order="stroke" filter="url(#halo)"',
    )
    return svg(defs, content)


def neon():
    defs = (
        gradient("bg", [(0, "#1B0B3D"), (1, "#3A0D58")])
        + glow("glow-pink", "#FF4FD8", 14, 0.9)
        + glow("glow-violet", "#8F7BFF", 14, 0.9)
    )
    line = 'fill="none" stroke-width="26" stroke-linejoin="round"'
    content = body("url(#bg)", "#FFFFFF", 0.1) + shapes(
        f'{line} stroke="#B6A8FF" filter="url(#glow-violet)"',
        f'{line} stroke="#FF8BE6" filter="url(#glow-pink)"',
    )
    return svg(defs, content)


# The hologram's body, and the one its iOS icon has in the dark look.
HOLOGRAM_LIGHT = [(0, "#C9F5EC"), (0.35, "#E4D9FF"), (0.65, "#FFD9EC"), (1, "#D3E9FF")]
HOLOGRAM_DARK = [(0, "#123A35"), (0.35, "#28204A"), (0.65, "#3E1B34"), (1, "#152B47")]


def sheen():
    """The hologram's light over the top half of its body."""
    return (
        f'<rect x="{MARGIN}" y="{MARGIN}" width="{BODY}" height="{BODY / 2}" rx="{RADIUS}" '
        'fill="url(#sheen)" opacity="0.35"/>'
    )


def hologram():
    defs = (
        gradient("bg", HOLOGRAM_LIGHT, 0, 0, 1, 1)
        + gradient("sheen", [(0, "#FFFFFF"), (1, "#FFFFFF00")], 0, 0, 0, 1)
    )
    line = 'fill="#FFFFFF" fill-opacity="0.35" stroke="#1E2230" stroke-width="26" stroke-linejoin="round"'
    content = (
        body("url(#bg)", "#FFFFFF", 0.6)
        + sheen()
        + shapes(line, line)
    )
    return svg(defs, content)


def sunset():
    defs = (
        gradient("bg", [(0, "#1D1236"), (1, "#2C1450")])
        + gradient("leg", [(0, "#FFC15E"), (1, "#FF5E7E")])
        + gradient("arch", [(0, "#8B6CFF"), (1, "#E64FC8")], 0, 0, 1, 1)
        + glow("glow", "#B45CFF", 22, 0.55)
    )
    content = body("url(#bg)", "#FFFFFF", 0.1) + shapes(
        'fill="url(#leg)" filter="url(#glow)"', 'fill="url(#arch)" fill-opacity="0.95" filter="url(#glow)"'
    )
    return svg(defs, content)


def sticker():
    rim, group = sticker_mark("#3F6BF0", "#F2633F", 58, "#8A6A2A", 0.3)
    defs = gradient("bg", [(0, "#F8EBC4"), (1, "#EFDCA6")]) + rim
    return svg(defs, body("url(#bg)") + group)


def monochrome():
    content = body("#FFFFFF") + shapes('fill="#111111"', 'fill="#111111"')
    return svg("", content)


def hologram_monochrome():
    """The Hologram's body with the Monochrome's solid mark."""
    defs = (
        gradient("bg", HOLOGRAM_LIGHT, 0, 0, 1, 1)
        + gradient("sheen", [(0, "#FFFFFF"), (1, "#FFFFFF00")], 0, 0, 0, 1)
    )
    content = body("url(#bg)", "#FFFFFF", 0.6) + sheen() + shapes('fill="#111111"', 'fill="#111111"')
    return svg(defs, content)


# The iOS icons are Icon Composer documents: the mark as layers over a fill,
# so the system draws the light, dark, tinted and clear looks from them.
IOS_SOURCES = ROOT / "Sources/BrowseriOS"


def hex_color(value, alpha=1.0):
    """An Icon Composer color from #RRGGBB."""
    channels = [int(value[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return "srgb:" + ",".join(f"{c:.5f}" for c in [*channels, alpha])


def solid(value):
    return {"solid": hex_color(value)}


def linear(top, bottom, start=(0.5, 0), stop=(0.5, 1)):
    return {
        "linear-gradient": [hex_color(top), hex_color(bottom)],
        "orientation": {"start": {"x": start[0], "y": start[1]}, "stop": {"x": stop[0], "y": stop[1]}},
    }


def looks(light, dark=None, tinted=None):
    """A property's value in the light look and, where it differs, in the dark
    and tinted ones."""
    values = [{"value": light}]
    if dark is not None:
        values.append({"appearance": "dark", "value": dark})
    if tinted is not None:
        values.append({"appearance": "tinted", "value": tinted})
    return values


def ios_svg(content, defs=""):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{CANVAS}" height="{CANVAS}" '
        f'viewBox="0 0 {CANVAS} {CANVAS}">{f"<defs>{defs}</defs>" if defs else ""}{content}</svg>\n'
    )


def ios_shape(path, paint, defs=""):
    """Shapes of the mark, painted alike, as one layer's picture."""
    paths = "".join(f'<path d="{p}" {paint}/>' for p in path)
    return ios_svg(f'<g transform="{mark_transform(IOS_MARK_WIDTH)}">{paths}</g>', defs)


def ios_gradient_shape(name, path, stops, x1=0, y1=0, x2=0, y2=1):
    return ios_shape([path], f'fill="url(#{name})"', gradient(name, stops, x1, y1, x2, y2))


def ios_outline(width=IOS_OUTLINE):
    """Both shapes of the mark grown by a white sticker outline, which also
    fills the gap between them."""
    line = f'fill="#FFFFFF" stroke="#FFFFFF" stroke-width="{width}" stroke-linejoin="round"'
    return ios_shape([mark.leg(), mark.arch()], line)


def ios_backdrop(stops):
    """A full-bleed body with the hologram's light over its top half, for a
    body of more colors than a fill takes."""
    # Icon Composer reads no alpha in #RRGGBBAA, so the light fades by stop-opacity.
    sheen_light = (
        '<linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#FFFFFF" stop-opacity="0.35"/>'
        '<stop offset="1" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient>'
    )
    return ios_svg(
        f'<rect width="{CANVAS}" height="{CANVAS}" fill="url(#bg)"/>'
        f'<rect width="{CANVAS}" height="{CANVAS / 2}" fill="url(#sheen)"/>',
        gradient("bg", stops, 0, 0, 1, 1) + sheen_light,
    )


def layer(name, glass=True, **properties):
    return {"glass": glass, "image-name": f"{name}.svg", "name": name, **properties}


def mark_group(layers, shadow="layer-color", shadow_opacity=0.5, translucency=0.2):
    return {
        "name": "Mark",
        "layers": layers,
        "lighting": "individual",
        "shadow": {"kind": shadow, "opacity": shadow_opacity},
        "specular": True,
        "translucency": {"enabled": translucency > 0, "value": translucency},
    }


def outline_group():
    return {
        "name": "Outline",
        "layers": [{"image-name": "outline.svg", "name": "outline"}],
        "lighting": "combined",
        "shadow": {"kind": "neutral", "opacity": 0.35},
        "specular": False,
    }


def hologram_group():
    """The iridescent body, a dark one in the dark look; the tinted look takes
    the system's own body instead."""
    return {
        "name": "Hologram",
        "layers": [
            layer("hologram-dark", glass=False, **{"opacity-specializations": looks(0, 1, 0)}),
            layer("hologram", glass=False, **{"opacity-specializations": looks(1, 0, 0)}),
        ],
        "lighting": "combined",
        "shadow": {"kind": "none", "opacity": 0},
        "specular": False,
    }


def icon_document(groups, light, dark="automatic"):
    return {
        "fill-specializations": looks(light, dark),
        "groups": groups,
        "supported-platforms": {"squares": "shared"},
    }


def ios_original():
    layers = {
        "outline.svg": ios_outline(),
        "arch.svg": ios_gradient_shape("arch", mark.arch(), [(0, "#FF8A98"), (0.55, "#F2475F"), (1, "#C92A47")], 0.1, 0, 0.9, 1),
        "leg.svg": ios_gradient_shape("leg", mark.leg(), [(0, "#5B6CFF"), (1, "#1B26A8")], 0.2, 0, 0.6, 1),
    }
    groups = [mark_group([layer("arch"), layer("leg")]), outline_group()]
    return layers, icon_document(groups, {"automatic-gradient": hex_color("#F2F3F8")})


def ios_candy():
    layers = {
        "outline.svg": ios_outline(56),
        "arch.svg": ios_gradient_shape("arch", mark.arch(), [(0, "#FFB0BE"), (1, "#F2648C")], 0, 0, 1, 1),
        "leg.svg": ios_gradient_shape("leg", mark.leg(), [(0, "#8EA0FF"), (1, "#5B5FEF")]),
    }
    groups = [mark_group([layer("arch"), layer("leg")]), outline_group()]
    fill = linear("#FBE3EC", "#E7D2F3", (0, 0), (1, 1))
    return layers, icon_document(groups, fill, linear("#3A2040", "#231A3C", (0, 0), (1, 1)))


def ios_neon():
    line = 'fill="none" stroke-width="30" stroke-linejoin="round"'
    layers = {
        "arch.svg": ios_shape([mark.arch()], f'{line} stroke="#FF8BE6"'),
        "leg.svg": ios_shape([mark.leg()], f'{line} stroke="#B6A8FF"'),
    }
    groups = [mark_group([layer("arch"), layer("leg")], shadow_opacity=1, translucency=0)]
    fill = linear("#1B0B3D", "#3A0D58")
    return layers, icon_document(groups, fill, linear("#12082A", "#28093E"))


def ios_hologram():
    stroke = 'fill="none" stroke="#1E2230" stroke-width="26" stroke-linejoin="round"'
    layers = {
        "hologram.svg": ios_backdrop(HOLOGRAM_LIGHT),
        "hologram-dark.svg": ios_backdrop(HOLOGRAM_DARK),
        "body.svg": ios_shape([mark.leg(), mark.arch()], 'fill="#FFFFFF" fill-opacity="0.35"'),
        "line.svg": ios_shape([mark.leg(), mark.arch()], stroke),
    }
    groups = [
        mark_group(
            [
                layer("line", glass=False, **{"fill-specializations": looks("automatic", solid("#ECEAF6"), solid("#FFFFFF"))}),
                layer("body", **{"opacity-specializations": looks(1, 0.5)}),
            ],
            shadow="neutral",
            shadow_opacity=0.25,
            translucency=0,
        ),
        hologram_group(),
    ]
    return layers, icon_document(groups, solid("#E4D9FF"), solid("#1E1A33"))


def ios_sunset():
    layers = {
        "arch.svg": ios_gradient_shape("arch", mark.arch(), [(0, "#8B6CFF"), (1, "#E64FC8")], 0, 0, 1, 1),
        "leg.svg": ios_gradient_shape("leg", mark.leg(), [(0, "#FFC15E"), (1, "#FF5E7E")]),
    }
    groups = [mark_group([layer("arch"), layer("leg")], shadow_opacity=0.8)]
    fill = linear("#1D1236", "#2C1450")
    return layers, icon_document(groups, fill, linear("#140C27", "#1F0E3A"))


def ios_sticker():
    layers = {
        "outline.svg": ios_outline(),
        "arch.svg": ios_shape([mark.arch()], 'fill="#F2633F"'),
        "leg.svg": ios_shape([mark.leg()], 'fill="#3F6BF0"'),
    }
    groups = [mark_group([layer("arch"), layer("leg")]), outline_group()]
    fill = linear("#F8EBC4", "#EFDCA6")
    return layers, icon_document(groups, fill, linear("#3A3122", "#28221A"))


def mono_mark():
    """The mark in solid ink, white in the dark and tinted looks, where the
    system tints by lightness."""
    picture = ios_shape([mark.leg(), mark.arch()], 'fill="#111111"')
    group = mark_group(
        [layer("mark", **{"fill-specializations": looks("automatic", solid("#F4F4F6"), solid("#FFFFFF"))})],
        shadow="neutral",
        shadow_opacity=0.3,
        translucency=0,
    )
    return picture, group


def ios_monochrome():
    picture, group = mono_mark()
    return {"mark.svg": picture}, icon_document([group], solid("#FFFFFF"), solid("#111111"))


def ios_hologram_monochrome():
    picture, group = mono_mark()
    layers = {
        "hologram.svg": ios_backdrop(HOLOGRAM_LIGHT),
        "hologram-dark.svg": ios_backdrop(HOLOGRAM_DARK),
        "mark.svg": picture,
    }
    return layers, icon_document([group, hologram_group()], solid("#E4D9FF"), solid("#1E1A33"))


IOS_ICONS = {
    "original": ios_original,
    "candy": ios_candy,
    "neon": ios_neon,
    "hologram": ios_hologram,
    "sunset": ios_sunset,
    "sticker": ios_sticker,
    "monochrome": ios_monochrome,
    "hologramMonochrome": ios_hologram_monochrome,
}


def ios_title(name):
    """The name in asset names: hologramMonochrome is HologramMonochrome."""
    return name[0].upper() + name[1:]


def ios_icon_path(name):
    return IOS_SOURCES / ("AppIcon.icon" if name == "original" else f"AppIcon-{ios_title(name)}.icon")


def write_ios_icon(name):
    layers, description = IOS_ICONS[name]()
    path = ios_icon_path(name)
    if path.exists():
        shutil.rmtree(path)
    assets = path / "Assets"
    assets.mkdir(parents=True)
    for file_name, content in layers.items():
        (assets / file_name).write_text(content)
    (path / "icon.json").write_text(json.dumps(description, indent=2) + "\n")


def favicon():
    """The Original icon for browser tabs: the body fills the box, without the
    shadow and the sticker's filter, which blur at 16 px."""
    defs = (
        gradient("bg", [(0, "#FFFFFF"), (1, "#F2F3F8")])
        + gradient("leg", [(0, "#5B6CFF"), (1, "#1B26A8")], 0.2, 0, 0.6, 1)
        + gradient("arch", [(0, "#FF8A98"), (0.55, "#F2475F"), (1, "#C92A47")], 0.1, 0, 0.9, 1)
    )
    outline = 'fill="#FFFFFF" stroke="#FFFFFF" stroke-width="58" stroke-linejoin="round"'
    content = (
        f'<rect x="{MARGIN}" y="{MARGIN}" width="{BODY}" height="{BODY}" rx="{RADIUS}" fill="url(#bg)"/>'
        f'<rect x="{MARGIN + 4}" y="{MARGIN + 4}" width="{BODY - 8}" height="{BODY - 8}" rx="{RADIUS - 4}" '
        'fill="none" stroke="#1B1F4A" stroke-opacity="0.12" stroke-width="8"/>'
        f'<g transform="{mark_transform(STICKER_WIDTH)}">'
        f'<path d="{mark.leg()}" {outline}/><path d="{mark.arch()}" {outline}/>'
        f'<path d="{mark.leg()}" fill="url(#leg)"/><path d="{mark.arch()}" fill="url(#arch)"/></g>'
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{MARGIN} {MARGIN} {BODY} {BODY}">'
        f"<defs>{defs}</defs>{content}</svg>\n"
    )


VARIANTS = {
    "original": original,
    "candy": candy,
    "neon": neon,
    "hologram": hologram,
    "sunset": sunset,
    "sticker": sticker,
    "monochrome": monochrome,
    "hologramMonochrome": hologram_monochrome,
}

ICON_SET_SIZES = [16, 32, 64, 128, 256, 512, 1024]


def render(source, size, destination):
    subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), source, "-o", str(destination)], check=True
    )


# The icon picker's pictures: 64 pt at 3x.
IOS_PREVIEW_SIZE = 192
DEVELOPER_DIR = os.environ.get("DEVELOPER_DIR", "/Applications/Xcode-27.2.0.app/Contents/Developer")
ICTOOL = pathlib.Path(DEVELOPER_DIR).parent / "Applications/Icon Composer.app/Contents/Executables/ictool"


def render_icon(document, rendition, size, destination):
    """Draws an Icon Composer document as iOS shows it in one look."""
    subprocess.run(
        [
            str(ICTOOL), str(document), "--export-image", "--output-file", str(destination),
            "--platform", "iOS", "--rendition", rendition,
            "--width", str(size), "--height", str(size), "--scale", "1",
        ],
        check=True,
        capture_output=True,
    )


def contents(images):
    return json.dumps({"images": images, "info": {"author": "xcode", "version": 1}}, indent=2) + "\n"


def write_ios_previews():
    """The picker's picture of each icon in the light and the dark look, drawn
    from its Icon Composer document, and the Original's for the widget."""
    for name in IOS_ICONS:
        document = ios_icon_path(name)
        preview = IOS_ASSETS / f"AppIconPreview-{ios_title(name)}.imageset"
        if preview.exists():
            shutil.rmtree(preview)
        preview.mkdir(parents=True)
        render_icon(document, "Default", IOS_PREVIEW_SIZE, preview / "preview.png")
        render_icon(document, "Dark", IOS_PREVIEW_SIZE, preview / "preview-dark.png")
        dark = {"appearances": [{"appearance": "luminosity", "value": "dark"}]}
        (preview / "Contents.json").write_text(
            contents(
                [
                    {"filename": "preview.png", "idiom": "universal"},
                    {**dark, "filename": "preview-dark.png", "idiom": "universal"},
                ]
            )
        )
        if name == "original":
            # The Home Screen widget shows the Original beside its search field.
            mark_set = WIDGET_ASSETS / "AppMark.imageset"
            mark_set.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(preview / "preview.png", mark_set / "mark.png")
            (mark_set / "Contents.json").write_text(contents([{"filename": "mark.png", "idiom": "universal"}]))


def main():
    FAVICON.write_text(favicon())
    with tempfile.TemporaryDirectory() as temporary:
        for name, draw in VARIANTS.items():
            source = pathlib.Path(temporary) / f"{name}.svg"
            source.write_text(draw())
            if name == "original":
                for size in ICON_SET_SIZES:
                    render(source, size, ICON_SET / f"icon_{size}.png")
            else:
                render(source, CANVAS, RESOURCES / f"openarc-icon-{name}.png")
    for name in IOS_ICONS:
        write_ios_icon(name)
    write_ios_previews()


if __name__ == "__main__":
    main()
