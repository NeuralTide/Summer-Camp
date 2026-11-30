#!/usr/bin/env bash
# Regenerate every raster icon from summer-camp.svg.
# Needs rsvg-convert (librsvg) and python3 with Pillow. The outputs are
# committed so packaging never depends on these tools.
set -euo pipefail
cd "$(dirname "$0")"

src=summer-camp.svg
mkdir -p png
for s in 16 24 32 48 64 128 256 512 1024; do
  rsvg-convert -w "$s" -h "$s" "$src" -o "png/${s}x${s}.png"
done
# Retina variants cargo-packager picks up for the macOS bundle.
cp png/32x32.png png/16x16@2x.png
cp png/64x64.png png/32x32@2x.png
cp png/256x256.png png/128x128@2x.png
cp png/512x512.png png/256x256@2x.png

python3 - <<'PY'
from PIL import Image
big = Image.open("png/1024x1024.png").convert("RGBA")
# Windows: one .ico with the sizes Explorer and the taskbar ask for.
big.save("summer-camp.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
# macOS: Pillow writes every ICNS size from the 1024 master.
big.save("summer-camp.icns")
PY
echo "icons written to $(pwd)"
