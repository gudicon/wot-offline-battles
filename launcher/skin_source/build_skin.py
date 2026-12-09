"""Build the classic launcher skin PNGs from the raw artwork.

This is a developer tool, not part of the launcher runtime. It needs Pillow
and a Windows font folder; the launcher itself only loads the PNG files this
script writes into ``launcher/skin``.

The raw artwork in ``raw/`` was generated for this skin with Codex image
generation; ``ART_PROMPT.md`` beside this script is the prompt. Text that
the launcher translates is drawn by Tk at runtime, never baked into a PNG.

Usage:
    python build_skin.py [RAW_ART_DIR] [OUTPUT_DIR]
"""

import os
import sys

from PIL import Image, ImageChops, ImageDraw, ImageEnhance, ImageFilter, ImageFont

WIDTH = 800
TITLE_H = 28
HEADER_H = 125
NAV_H = 27
BODY_H = 325
FOOTER_H = 95
PANEL_W = 300
PANEL_RGB = (22, 20, 16)  # classic_skin.PANEL
NAV_RGB = (23, 22, 19)  # classic_skin.NAV
FOOTER_RGB = (27, 26, 23)  # classic_skin.FOOTER
PLAY_SIZE = (230, 36)
TILE_SIZE = (205, 86)
FONTS = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "Fonts")


def font(name, size, variation=None):
    face = ImageFont.truetype(os.path.join(FONTS, name), size)
    if variation:
        face.set_variation_by_name(variation)
    return face


def cover(image, size, focus=(0.5, 0.5)):
    """Scale ``image`` to fill ``size`` and crop around ``focus``."""
    width, height = size
    scale = max(float(width) / image.width, float(height) / image.height)
    scaled = image.resize(
        (int(round(image.width * scale)), int(round(image.height * scale))),
        Image.LANCZOS)
    left = int((scaled.width - width) * focus[0])
    top = int((scaled.height - height) * focus[1])
    return scaled.crop((left, top, left + width, top + height))


def horizontal_fade(size, start, end, left_alpha, right_alpha):
    """An alpha mask that ramps between two x positions."""
    width, height = size
    mask = Image.new("L", size, left_alpha)
    draw = ImageDraw.Draw(mask)
    for x in range(width):
        if x <= start:
            value = left_alpha
        elif x >= end:
            value = right_alpha
        else:
            t = float(x - start) / (end - start)
            value = int(left_alpha + (right_alpha - left_alpha) * t)
        draw.line([(x, 0), (x, height)], fill=value)
    return mask


def vertical_gradient(size, top, bottom):
    width, height = size
    image = Image.new("RGB", size)
    draw = ImageDraw.Draw(image)
    for y in range(height):
        t = float(y) / max(1, height - 1)
        color = tuple(int(a + (b - a) * t) for a, b in zip(top, bottom))
        draw.line([(0, y), (width, y)], fill=color)
    return image


def metal(raw, size, brightness=1.0, offset=(0, 0)):
    texture = raw["metal_texture"]
    tile = texture.crop((offset[0], offset[1],
                         offset[0] + size[0], offset[1] + size[1]))
    if tile.size != size:
        tile = cover(texture, size)
    return ImageEnhance.Brightness(tile).enhance(brightness)


def bevel(image, light=(92, 88, 80), dark=(8, 8, 7)):
    draw = ImageDraw.Draw(image)
    width, height = image.size
    draw.line([(0, 0), (width - 1, 0)], fill=light)
    draw.line([(0, 0), (0, height - 1)], fill=light)
    draw.line([(0, height - 1), (width - 1, height - 1)], fill=dark)
    draw.line([(width - 1, 0), (width - 1, height - 1)], fill=dark)
    return image


def metallic_text(canvas, position, text, face):
    """Draw text filled with a steel gradient, an outline and a shadow."""
    draw = ImageDraw.Draw(canvas)
    left, top, right, bottom = draw.textbbox(position, text, font=face)
    size = (right - left + 8, bottom - top + 8)
    mask = Image.new("L", canvas.size, 0)
    ImageDraw.Draw(mask).text(position, text, font=face, fill=255)
    shadow = mask.filter(ImageFilter.GaussianBlur(4))
    canvas.paste((0, 0, 0), (0, 0), shadow)
    outline = mask.filter(ImageFilter.MaxFilter(5))
    canvas.paste((14, 13, 11), (0, 0), outline)
    fill = Image.new("RGB", canvas.size)
    gradient = vertical_gradient(
        (size[0], size[1]), (236, 234, 226), (112, 110, 104))
    band = vertical_gradient((size[0], size[1] // 2), (250, 249, 244),
                             (176, 174, 168))
    gradient.paste(band, (0, 0))
    fill.paste(gradient, (left - 4, top - 4))
    canvas.paste(fill, (0, 0), mask)


def build_title(raw):
    image = metal(raw, (WIDTH, TITLE_H), 0.75, (40, 40))
    overlay = vertical_gradient((WIDTH, TITLE_H), (46, 44, 40), (20, 19, 17))
    image = Image.blend(image, overlay, 0.55)
    draw = ImageDraw.Draw(image)
    draw.line([(0, TITLE_H - 1), (WIDTH, TITLE_H - 1)], fill=(6, 6, 5))
    return image


def build_header(raw):
    art = cover(raw["header_strip"], (WIDTH, HEADER_H), (0.55, 0.55))
    art = ImageEnhance.Brightness(art).enhance(1.15)
    dark = Image.new("RGB", art.size, (10, 9, 8))
    art = Image.composite(dark, art, horizontal_fade(
        art.size, 260, 420, 150, 0))
    metallic_text(art, (22, 22), "OFFLINE",
                  font("bahnschrift.ttf", 46, b"Bold Condensed"))
    metallic_text(art, (22, 64), "BATTLES",
                  font("bahnschrift.ttf", 46, b"Bold Condensed"))
    draw = ImageDraw.Draw(art)
    draw.text((176, 92), "0.9.22", fill=(200, 112, 40),
              font=font("bahnschrift.ttf", 17, b"SemiBold Condensed"))
    draw.line([(0, HEADER_H - 1), (WIDTH, HEADER_H - 1)], fill=(6, 6, 5))
    return art


def build_tile(source, focus, hover):
    tile = cover(source, TILE_SIZE, focus)
    shade = vertical_gradient(TILE_SIZE, (0, 0, 0), (0, 0, 0))
    tile = Image.composite(shade, tile, horizontal_fade(
        TILE_SIZE, 30, 150, 205, 40))
    tile = ImageEnhance.Brightness(tile).enhance(1.25 if hover else 1.0)
    framed = Image.new("RGB", (TILE_SIZE[0] + 4, TILE_SIZE[1] + 4), (8, 8, 7))
    framed.paste(tile, (2, 2))
    draw = ImageDraw.Draw(framed)
    edge = (196, 108, 36) if hover else (78, 74, 66)
    draw.rectangle([(0, 0), (framed.width - 1, framed.height - 1)],
                   outline=edge)
    chevron = (232, 72, 40) if hover else (190, 40, 30)
    for index in range(3):
        x = 10 + index * 6
        draw.line([(x, framed.height - 30), (x + 4, framed.height - 24),
                   (x, framed.height - 18)], fill=chevron, width=2)
    return framed


def build_nav(raw):
    # Solid, so the Tk links placed on it blend in (classic_skin.NAV).
    image = Image.new("RGB", (WIDTH, NAV_H), NAV_RGB)
    draw = ImageDraw.Draw(image)
    draw.line([(0, 0), (WIDTH, 0)], fill=(58, 55, 49))
    draw.line([(0, NAV_H - 1), (WIDTH, NAV_H - 1)], fill=(4, 4, 4))
    return image


def build_body(raw):
    art = cover(raw["bg_battle"], (WIDTH, BODY_H), (0.75, 0.42))
    art = ImageEnhance.Contrast(art).enhance(1.05)
    panel = Image.new("RGB", art.size, PANEL_RGB)
    art = Image.composite(panel, art, horizontal_fade(
        art.size, PANEL_W - 6, PANEL_W + 70, 255, 0))
    # Keep the activity log readable without hiding the vehicle.
    black = Image.new("RGB", art.size, (0, 0, 0))
    mask = Image.new("L", (WIDTH, BODY_H), 0)
    draw = ImageDraw.Draw(mask)
    for y in range(BODY_H - 150, BODY_H):
        value = min(150, int(150 * (y - (BODY_H - 150)) / 40.0))
        draw.line([(PANEL_W, y), (WIDTH, y)], fill=value)
    art = Image.composite(black, art, mask)
    draw = ImageDraw.Draw(art)
    draw.line([(PANEL_W - 1, 0), (PANEL_W - 1, BODY_H)], fill=(36, 34, 30))
    return art


def build_footer(raw):
    image = metal(raw, (WIDTH, FOOTER_H), 0.95, (120, 300))
    shade = vertical_gradient((WIDTH, FOOTER_H), (34, 32, 29), (18, 17, 15))
    image = Image.blend(image, shade, 0.45)
    draw = ImageDraw.Draw(image)
    # The link row and the notice row hold Tk widgets: keep them solid
    # (classic_skin.FOOTER) so the widgets blend in.
    draw.rectangle([(0, 0), (WIDTH, 28)], fill=FOOTER_RGB)
    draw.rectangle([(0, 75), (WIDTH, FOOTER_H)], fill=FOOTER_RGB)
    draw.line([(0, 74), (WIDTH, 74)], fill=(40, 38, 34))
    draw.line([(0, 0), (WIDTH, 0)], fill=(60, 57, 51))
    draw.line([(0, 28), (WIDTH, 28)], fill=(8, 8, 7))
    draw.line([(0, 29), (WIDTH, 29)], fill=(56, 53, 47))
    # Recessed status field; the launcher places its status text inside.
    field = (8, 36, WIDTH - PLAY_SIZE[0] - 18, 70)
    draw.rectangle(field, fill=(10, 10, 9), outline=(4, 4, 4))
    draw.line([(field[0], field[3]), (field[2], field[3])], fill=(70, 66, 58))
    draw.line([(field[2], field[1]), (field[2], field[3])], fill=(70, 66, 58))
    return image


def build_play(raw, state):
    source = raw["button_red"]
    # The generated button sits on a gray field: take only the button.
    box = source.getbbox()
    gray = Image.new("RGB", source.size, source.getpixel((4, 4)))
    difference = ImageChops.difference(source.convert("RGB"), gray)
    box = difference.convert("L").point(lambda v: 255 if v > 24 else 0).getbbox()
    button = source.convert("RGB").crop(box).resize(PLAY_SIZE, Image.LANCZOS)
    if state == "hover":
        button = ImageEnhance.Brightness(button).enhance(1.3)
    elif state == "pressed":
        button = ImageEnhance.Brightness(button).enhance(0.75)
    elif state == "disabled":
        button = ImageEnhance.Color(button).enhance(0.15)
        button = ImageEnhance.Brightness(button).enhance(0.7)
    return button


def build_led(color):
    size = 18
    image = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.ellipse([(1, 1), (size - 2, size - 2)], fill=(20, 20, 18, 255),
                 outline=(80, 76, 68, 255))
    glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([(3, 3), (size - 4, size - 4)],
                                 fill=color + (255,))
    image.alpha_composite(glow)
    highlight = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(highlight).ellipse([(6, 5), (10, 8)],
                                      fill=(255, 255, 255, 150))
    image.alpha_composite(highlight)
    return image


def build_caption_button(kind, hover):
    size = (22, 20)
    top, bottom = ((88, 84, 76), (44, 42, 38)) if hover else (
        (62, 59, 54), (30, 29, 26))
    image = vertical_gradient(size, top, bottom)
    bevel(image, (110, 106, 96), (6, 6, 5))
    draw = ImageDraw.Draw(image)
    ink = (240, 236, 226) if hover else (200, 196, 186)
    if kind == "close":
        draw.line([(7, 6), (14, 13)], fill=ink, width=2)
        draw.line([(14, 6), (7, 13)], fill=ink, width=2)
    elif kind == "minimize":
        draw.rectangle([(6, 12), (15, 14)], fill=ink)
    elif kind == "settings":
        # A plain cog: ring plus eight teeth.
        center = (11, 10)
        for angle in range(0, 360, 45):
            import math
            x = center[0] + 6 * math.cos(math.radians(angle))
            y = center[1] + 6 * math.sin(math.radians(angle))
            draw.rectangle([(x - 1, y - 1), (x + 1, y + 1)], fill=ink)
        draw.ellipse([(6, 5), (16, 15)], outline=ink, width=2)
        draw.ellipse([(9, 8), (13, 12)], fill=bottom)
    return image


def build_icon(raw):
    """A small shield emblem, used for the window and the executable."""
    size = 256
    image = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    shield = [(28, 20), (228, 20), (228, 120), (128, 236), (28, 120)]
    draw.polygon(shield, fill=(36, 34, 30, 255))
    inner = [(44, 36), (212, 36), (212, 114), (128, 212), (44, 114)]
    texture = cover(raw["metal_texture"], (size, size)).convert("RGBA")
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).polygon(inner, fill=255)
    image.paste(ImageEnhance.Brightness(texture).enhance(2.2), (0, 0), mask)
    draw.line(shield + [shield[0]], fill=(196, 108, 36, 255), width=10)
    import math
    star = []
    for index in range(10):
        radius = 62 if index % 2 == 0 else 25
        angle = math.radians(-90 + index * 36)
        star.append((128 + radius * math.cos(angle),
                     110 + radius * math.sin(angle)))
    draw.polygon(star, fill=(178, 22, 26, 255), outline=(20, 8, 6, 255))
    return image


def main(argv):
    here = os.path.dirname(os.path.abspath(__file__))
    raw_dir = argv[1] if len(argv) > 1 else os.path.join(here, "raw")
    output = argv[2] if len(argv) > 2 else os.path.join(
        os.path.dirname(here), "skin")
    if not os.path.isdir(output):
        os.makedirs(output)
    raw = {}
    for name in ("bg_battle", "header_strip", "tile_garage", "tile_workshop",
                 "metal_texture", "button_red"):
        for extension in (".png", ".jpg"):
            path = os.path.join(raw_dir, name + extension)
            if os.path.isfile(path):
                raw[name] = Image.open(path).convert("RGB")
                break
        else:
            print("missing raw artwork: %s" % name)
            return 2

    outputs = {
        "title.png": build_title(raw),
        "header.png": build_header(raw),
        "nav.png": build_nav(raw),
        "body.png": build_body(raw),
        "footer.png": build_footer(raw),
        "tile_saves.png": build_tile(raw["tile_garage"], (0.4, 0.45), False),
        "tile_saves_hover.png": build_tile(
            raw["tile_garage"], (0.4, 0.45), True),
        "tile_workshop.png": build_tile(
            raw["tile_workshop"], (0.6, 0.55), False),
        "tile_workshop_hover.png": build_tile(
            raw["tile_workshop"], (0.6, 0.55), True),
        "led_green.png": build_led((70, 220, 60)),
        "led_amber.png": build_led((240, 170, 40)),
        "led_red.png": build_led((220, 40, 30)),
    }
    for state in ("normal", "hover", "pressed", "disabled"):
        outputs["play_%s.png" % state] = build_play(raw, state)
    for kind in ("settings", "minimize", "close"):
        outputs["caption_%s.png" % kind] = build_caption_button(kind, False)
        outputs["caption_%s_hover.png" % kind] = build_caption_button(
            kind, True)
    icon = build_icon(raw)
    outputs["icon.png"] = icon.resize((32, 32), Image.LANCZOS)
    for name, image in sorted(outputs.items()):
        image.save(os.path.join(output, name), optimize=True)
        print("%-28s %dx%d" % (name, image.width, image.height))
    icon.save(os.path.join(output, "app.ico"),
              sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (256, 256)])
    print("app.ico")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
