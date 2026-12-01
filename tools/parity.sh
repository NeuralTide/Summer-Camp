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
  # Lesson player: reached by clicking in the web app. "read" is the notes
  # page; a number puts that exercise of tools/smoke-data first.
  "reading        @read                      lesson"
  "ex-choice      @0                         exercise:0"
  "ex-multi       @1                         exercise:0"
  "ex-truefalse   @2                         exercise:0"
  "ex-wordbank    @3                         exercise:0"
  "ex-blanks      @4                         exercise:0"
  "ex-pairs       @5                         exercise:0"
  "ex-order       @6                         exercise:0"
  "ex-categorize  @7                         exercise:0"
  "ex-short       @8                         exercise:0"
  "ex-flashcard   @9                         exercise:0"
)
want=("$@")
status=0
for row in "${pages[@]}"; do
  read -r name web native <<<"$row"
  if [ ${#want[@]} -gt 0 ] && [[ ! " ${want[*]} " =~ " $name " ]]; then continue; fi
  # Remove previous outputs so a failed capture cannot masquerade as a fresh pair.
  for suffix in web native side diff; do rm -f "$out/$name.$suffix.png"; done
  script=""; data=""; fixture=""
  if [[ $web == @* ]]; then
    step=${web#@}; web=/course/course-smoke
    fixture=$(mktemp -d); data=$fixture/data; cp -r "$root/tools/smoke-data" "$data"
    if [ "$step" != read ]; then
      python3 - "$data/courses/course-smoke.json" "$step" <<'PY'
import json, sys
p, k = sys.argv[1], int(sys.argv[2])
c = json.load(open(p))
ex = c["units"][0]["lessons"][0]["exercises"]
c["units"][0]["lessons"][0]["exercises"] = ex[k:] + ex[:k]
json.dump(c, open(p, "w"))
PY
    fi
    script="(await until('.node')).click(); (await until('.node-panel__action')).click(); await until('.player');"
    [ "$step" != read ] && script+=" await sleep(300); (await until('.player__nav .btn--primary')).click(); await sleep(400);"
  fi
  METAHARNESS_DIR=$data SCRIPT=$script "$root/tools/capture-web.sh" "$out/$name.web.png" "$web" || { echo "web capture failed: $name" >&2; status=1; [ -z "$fixture" ] || rm -rf "$fixture"; continue; }
  METAHARNESS_DIR=$data "$root/tools/capture-native.sh" "$out/$name.native.png" "$native" 6 || { echo "native capture failed: $name" >&2; status=1; [ -z "$fixture" ] || rm -rf "$fixture"; continue; }
  [ -z "$fixture" ] || rm -rf "$fixture"
  magick "$out/$name.web.png" "$out/$name.native.png" +append "$out/$name.side.png"
  diff=$(magick compare -metric AE -fuzz 8% "$out/$name.web.png" "$out/$name.native.png" "$out/$name.diff.png" 2>&1 >/dev/null | awk '{print $1}')
  total=$(magick identify -format '%[fx:w*h]' "$out/$name.web.png")
  printf '%-10s %6.2f%% of pixels differ\n' "$name" "$(echo "$diff $total" | awk '{printf "%.2f", 100*$1/$2}')"
done
exit "$status"
