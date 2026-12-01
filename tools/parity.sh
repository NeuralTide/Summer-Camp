#!/usr/bin/env bash
# Capture screens from the web app (reference) and the native app on the same
# fixture data, and write side-by-side and difference images.
#   tools/parity.sh OUT_DIR [name ...]
# Needs a release build (cargo build --release -p camp-app), sway, grim,
# ImageMagick and a Playwright Chromium in ~/.cache/ms-playwright.
set -uo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:?output dir}; shift
mkdir -p "$out"
# name  web-path  native CAMP_START_PAGE
pages=(
  "library        /                          library"
  "build          /build                     build"
  "transfer       /transfer                  transfer"
  "profile        /profile                   profile"
  "settings       /settings                  settings"
  "course         /course/course-smoke       course:course-smoke"
  "review         /course/course-review      course:course-review"
)
want=("$@")
for row in "${pages[@]}"; do
  read -r name web native <<<"$row"
  if [ ${#want[@]} -gt 0 ] && [[ ! " ${want[*]} " =~ " $name " ]]; then continue; fi
  "$root/tools/capture-web.sh" "$out/$name.web.png" "$web" || { echo "web capture failed: $name"; continue; }
  "$root/tools/capture-native.sh" "$out/$name.native.png" "$native" 6 || { echo "native capture failed: $name"; continue; }
  magick "$out/$name.web.png" "$out/$name.native.png" +append "$out/$name.side.png"
  diff=$(magick compare -metric AE -fuzz 8% "$out/$name.web.png" "$out/$name.native.png" "$out/$name.diff.png" 2>&1 >/dev/null | awk '{print $1}')
  total=$(magick identify -format '%[fx:w*h]' "$out/$name.web.png")
  printf '%-10s %6.2f%% of pixels differ\n' "$name" "$(echo "$diff $total" | awk '{printf "%.2f", 100*$1/$2}')"
done
