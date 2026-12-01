#!/usr/bin/env bash
# Open each top-level screen of the native app on a private Xvfb display and
# fail if any of them panics or logs an error while rendering. Pixels are not
# checked (GPUI under Xvfb + lavapipe can present black frames); the render
# code still runs every frame, which is what this catches.
#   tools/smoke-pages.sh [DATA_DIR]   (default: a copy of ~/.metaharness)
set -uo pipefail
bin=${CAMP_BIN:-target/debug/summer-camp}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
data=${1:-}
if [ -z "$data" ]; then cp -r "${METAHARNESS_DIR:-$HOME/.metaharness}" "$work/data"; data=$work/data; fi
icd=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -1)
status=0
run() { # data page
  local page=$2 disp=:$(( 100 + RANDOM % 400 ))
  Xvfb "$disp" -screen 0 1440x960x24 -nolisten tcp >/dev/null 2>&1 & local xvfb=$!
  for _ in $(seq 100); do [ -e "/tmp/.X11-unix/X${disp#:}" ] && break; sleep 0.05; done
  env -u WAYLAND_DISPLAY DISPLAY=$disp ${icd:+VK_ICD_FILENAMES=$icd} METAHARNESS_DIR="$1" \
    CAMP_START_PAGE=$page RUST_BACKTRACE=1 "$bin" >"$work/$page.log" 2>&1 & local app=$!
  sleep "${SMOKE_SECONDS:-6}"
  local alive=no; if kill -0 $app 2>/dev/null; then alive=yes; kill $app; fi
  wait $app 2>/dev/null; kill $xvfb 2>/dev/null; wait $xvfb 2>/dev/null
  local problems; problems=$(grep -E 'panicked|\[ERROR' "$work/$page.log" | grep -v 'no xinput mouse pointers')
  if [ $alive = no ] || [ -n "$problems" ]; then
    echo "FAIL $page"; echo "$problems"; tail -5 "$work/$page.log"; status=1
  else
    echo "ok   $page"
  fi
}
for page in home library build transfer profile settings course lesson exercise results quiz-results; do run "$data" $page; done
# A fixture with one lesson holding every exercise type, so each renders once.
cp -r "$(dirname "$0")/smoke-data" "$work/fixture"
for n in 0 1 2 3 4 5 6 7 8 9; do run "$work/fixture" "exercise:$n"; done
run "$work/fixture" "course:course-review"
run "$work/fixture" "course:course-smoke"
run "$work/fixture" "sources:course-smoke"
run "$work/fixture" provenance
run "$work/fixture" docks
run "$work/fixture" tutor
exit $status
