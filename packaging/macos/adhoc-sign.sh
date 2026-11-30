#!/usr/bin/env bash
# cargo-packager before-each-package-command hook (wired in by configure.sh
# only when there is no Developer ID). It runs before every format; formats
# run app then dmg, so at the dmg step the .app exists and is signed ad hoc
# before it is copied into the disk image.
set -euo pipefail
[[ "${CARGO_PACKAGER_FORMAT:-}" == "dmg" ]] || exit 0

app=$(find target/packager -maxdepth 1 -name '*.app' -print -quit)
[[ -n "$app" ]] || { echo "adhoc-sign: no .app in target/packager" >&2; exit 1; }
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"
