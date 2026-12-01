#!/usr/bin/env bash
# Screenshot the TS web app (the reference) with headless Chromium.
#   tools/capture-web.sh OUT.png [PATH] [SECONDS]
# PATH is a web route ("/", "/build", "/course/<id>", ...). Serves a copy of
# tools/smoke-data (or METAHARNESS_DIR) from packages/server/dist on a free port.
set -euo pipefail
out=$(realpath -m "$1"); path=${2:-/}; wait=${3:-6}
root=$(cd "$(dirname "$0")/.." && pwd)
size=${SIZE:-1440x960}
chrome=${CHROME:-$(ls -d "$HOME"/.cache/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-linux64/chrome-headless-shell 2>/dev/null | sort -V | tail -1)}
run=$(mktemp -d)
trap 'kill $server 2>/dev/null || true; rm -rf "$run"' EXIT
data=${METAHARNESS_DIR:-}
if [ -z "$data" ]; then cp -r "$root/tools/smoke-data" "$run/data"; data=$run/data; fi
port=$(( 20000 + RANDOM % 20000 ))
node "$root/packages/server/dist/bin.js" --dir "$data" --port $port --no-open >"$run/server.log" 2>&1 & server=$!
for _ in $(seq 100); do curl -s -o /dev/null "http://127.0.0.1:$port/" && break; sleep 0.1; done
# Headless Chromium hints fonts fully on Linux, rounding every glyph advance to
# a whole pixel (Plex Sans at 13px set 6% wider, wrapping lines early). Chrome
# on macOS and Windows positions glyphs fractionally, as GPUI does.
CHROME_FLAGS=${CHROME_FLAGS---font-render-hinting=none} node "$root/tools/web-shot.mjs" "$chrome" "http://127.0.0.1:$port$path" "$out" "${size%x*}" "${size#*x}" "${READY:-.page, .player, .results}" "${wait}00" "${SCRIPT:-}"
[ -s "$out" ] || { echo "no screenshot"; cat "$run/server.log"; exit 1; }
