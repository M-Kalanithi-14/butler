"""Makes the guide pictures small: 256-colour palette, no dither (the pictures are flat UI colours and text).
Usage: python optimize-png.py file.png ... ; prints the total size before and after. Deterministic."""
import os
import sys
import time

from PIL import Image

before = after = 0
for f in sys.argv[1:]:
    before += os.path.getsize(f)
    im = Image.open(f).convert("RGB")
    q = im.quantize(colors=256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    tmp = f + ".tmp"
    q.save(tmp, format="PNG", optimize=True)
    for attempt in range(10):  # Windows may hold a file for a moment (a virus scanner, the indexer)
        try:
            os.replace(tmp, f)
            break
        except OSError:
            if attempt == 9:
                raise
            time.sleep(0.5)
    after += os.path.getsize(f)
print(f"size: {before / 1024:.0f} KB -> {after / 1024:.0f} KB ({len(sys.argv) - 1} files)")
