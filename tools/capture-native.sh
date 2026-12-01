#!/usr/bin/env bash
# Screenshot the native app inside a private headless sway session.
#   tools/capture-native.sh OUT.png [CAMP_START_PAGE] [SECONDS]
# Env: METAHARNESS_DIR (data to show; defaults to tools/smoke-data copy),
#      CAMP_BIN (default target/release/summer-camp), SIZE (default 1440x960).
set -euo pipefail
out=$(realpath -m "$1"); page=${2:-home}; wait=${3:-5}
root=$(cd "$(dirname "$0")/.." && pwd)
bin=${CAMP_BIN:-$root/target/release/summer-camp}
size=${SIZE:-1440x960}
run=$(mktemp -d)
trap 'kill $app $sway 2>/dev/null || true; rm -rf "$run"' EXIT
data=${METAHARNESS_DIR:-}
if [ -z "$data" ]; then cp -r "$root/tools/smoke-data" "$run/data"; data=$run/data; fi
cat >"$run/sway.conf" <<CONF
output * resolution $size position 0 0 scale 1
default_border none
default_floating_border none
for_window [app_id=".*"] fullscreen enable
seat * hide_cursor 1
CONF
export XDG_RUNTIME_DIR=$run WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=${WLR_RENDERER:-pixman}
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
sway -c "$run/sway.conf" >"$run/sway.log" 2>&1 & sway=$!
for _ in $(seq 100); do ls "$run"/wayland-* >/dev/null 2>&1 && break; sleep 0.05; done
export WAYLAND_DISPLAY=$(basename "$(ls "$run"/wayland-* | grep -v lock | head -1)")
launch() {
  VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -1)} METAHARNESS_DIR=$data CAMP_START_PAGE=$page "$bin" >"${out%.png}.log" 2>&1 &
  app=$!
  sleep "$wait"
  kill -0 $app 2>/dev/null || { echo "app exited:"; cat "${out%.png}.log"; exit 1; }
}
# lavapipe occasionally never presents a first frame; a black capture means
# grab again, and if it stays black, start the app over once.
for attempt in 1 2; do
  launch
  for _ in 1 2 3 4 5; do
    grim "$out"
    [ "$(magick "$out" -format '%[fx:mean>0.02]' info:)" = 1 ] && exit 0
    sleep 2
  done
  kill "$app" 2>/dev/null || true
  wait "$app" 2>/dev/null || true
done
echo "still black after relaunch" >&2
exit 1
