"""Regenerates the MSI installer artwork in src-tauri/wix/ (24-bit BMP).

  python scripts/gen-installer-images.py     (needs Pillow: pip install pillow)

banner.bmp  493x58   top strip of the inner pages; the page title is drawn over its left side,
                     so the logo goes on the right.
dialog.bmp  493x312  whole Welcome / Finish page; the text is drawn over the right ~2/3,
                     so the logo sits in the tinted left panel.
Colour: the app's primary blue #0037B0; font: Segoe UI (the app font).
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parent.parent
out = root / "src-tauri" / "wix"
icon = Image.open(root / "src-tauri" / "icons" / "128x128.png").convert("RGBA")
PRIMARY = (0, 55, 176)
PANEL = (239, 246, 255)  # app "surface variant" tint
FONTS = Path("C:/Windows/Fonts")


def font(name: str, size: int):
    try:
        return ImageFont.truetype(str(FONTS / name), size)
    except OSError:
        return ImageFont.load_default()


def paste(img: Image.Image, size: int, xy: tuple[int, int]) -> None:
    small = icon.resize((size, size), Image.LANCZOS)
    img.paste(small, xy, small)


# Banner
b = Image.new("RGB", (493, 58), "white")
d = ImageDraw.Draw(b)
f = font("segoeuib.ttf", 22)
text = "SoleCopy"
w = d.textlength(text, font=f)
paste(b, 36, (493 - 15 - 36, 11))
d.text((493 - 15 - 36 - 8 - w, 14), text, font=f, fill=PRIMARY)
d.line([(0, 57), (493, 57)], fill=(226, 232, 240))
b.save(out / "banner.bmp", format="BMP")

# Dialog
g = Image.new("RGB", (493, 312), "white")
d = ImageDraw.Draw(g)
d.rectangle([0, 0, 163, 312], fill=PANEL)
d.line([(163, 0), (163, 312)], fill=(226, 232, 240))
paste(g, 96, (34, 70))
f = font("segoeuib.ttf", 24)
w = d.textlength("SoleCopy", font=f)
d.text(((164 - w) / 2, 178), "SoleCopy", font=f, fill=PRIMARY)
f2 = font("segoeui.ttf", 11)
sub = "Duplicate file finder"
w = d.textlength(sub, font=f2)
d.text(((164 - w) / 2, 212), sub, font=f2, fill=(71, 85, 105))
g.save(out / "dialog.bmp", format="BMP")
print("wrote", out / "banner.bmp", out / "dialog.bmp")
