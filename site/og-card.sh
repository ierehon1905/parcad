#!/usr/bin/env bash
# Draw public/og.png, the 1200×630 card a shared link unfurls as.
#
# The picture is pictures/desk-knob.jpg: a desk knob modelled in ParCAD, its
# exported meshes rendered in Blender. Only the two lines of type are set here,
# in Geist from Google Fonts — the face the page loads. Rerun this; never edit
# the PNG.
set -euo pipefail
cd "$(dirname "$0")"

for tool in rsvg-convert python3 curl; do
  command -v "$tool" >/dev/null || {
    echo "need $tool. rsvg-convert: brew install librsvg" >&2
    exit 1
  }
done
python3 -c "import PIL" 2>/dev/null || { echo "need Pillow: python3 -m pip install pillow" >&2; exit 1; }

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

mkdir "$WORK/fonts"
curl -sf "https://fonts.googleapis.com/css2?family=Geist:wght@300;500" \
  | grep -o 'https://[^)]*\.ttf' \
  | (cd "$WORK/fonts" && xargs -n1 curl -sfO)
[[ $(ls "$WORK/fonts" | wc -l) -eq 2 ]] || { echo "Google Fonts did not return Geist 300 and 500 as TTF" >&2; exit 1; }
# rsvg-convert finds fonts through fontconfig; this one knows Geist and nothing else.
cat > "$WORK/fonts.conf" <<EOF
<?xml version="1.0"?>
<fontconfig><dir>$WORK/fonts</dir><cachedir>$WORK/fonts-cache</cachedir></fontconfig>
EOF

python3 - pictures/desk-knob.jpg "$WORK/part.jpg" <<'PY'
import sys
from PIL import Image

picture = Image.open(sys.argv[1]).convert("RGB")
# The knob with air around it, in the proportions of the card's right half.
height = picture.height * 0.86
width = height * 600 / 630
left = picture.width * 0.525 - width / 2
top = picture.height * 0.54 - height / 2
picture.crop((int(left), int(top), int(left + width), int(top + height))).resize((1200, 1260), Image.LANCZOS).save(sys.argv[2], quality=92)
PY

cp public/favicon.svg "$WORK/mark.svg"
# Colours are app/app.css's @theme tokens, as literals: an SVG rendered on its own reads no stylesheet.
cat > "$WORK/card.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
  <rect width="1200" height="630" fill="#000000"/>
  <image x="600" y="0" width="600" height="630" href="part.jpg"/>
  <image x="60" y="60" width="52" height="52" href="mark.svg"/>
  <text x="124" y="96" font-family="Geist" font-weight="500" font-size="30" letter-spacing="-0.4" fill="#eef1f5">ParCAD</text>
  <text font-family="Geist" font-weight="300" font-size="64" letter-spacing="-1.6" fill="#eef1f5">
    <tspan x="64" y="494">Open-source CAD</tspan>
    <tspan x="64" y="560">your AI can check</tspan>
  </text>
</svg>
SVG

FONTCONFIG_FILE="$WORK/fonts.conf" PANGOCAIRO_BACKEND=fc \
  rsvg-convert -w 1200 -h 630 "$WORK/card.svg" -o public/og.png
echo "wrote site/public/og.png"
