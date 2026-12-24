"""Draws welcome.bmp, the picture on the first and last page of the setup and of the uninstaller (164 x 314, the size
NSIS wants): Butler's icon on the dark colour of the website, and a terminal prompt, because Butler is used from one.
Run again only when the icon or the colours change:  python make-welcome.py  (needs Pillow)"""
from pathlib import Path
from PIL import Image, ImageDraw

here = Path(__file__).resolve().parent
ink, paper, accent = (0x1F, 0x1B, 0x16), (0xEF, 0xE9, 0xDE), (0xE8, 0x80, 0x5C)
img = Image.new("RGB", (164, 314), ink)
icon = Image.open(here / "../../../assets/icon/butler.ico").convert("RGBA").resize((128, 128), Image.LANCZOS)
img.paste(icon, (18, 36), icon)
d = ImageDraw.Draw(img)
d.line([(40, 218), (64, 238), (40, 258)], fill=accent, width=6, joint="curve")
d.line([(78, 260), (118, 260)], fill=paper, width=6)
img.save(here / "welcome.bmp")
