#!/usr/bin/env bash
# Rebuild the AppImage cargo-packager produced, swapping in our own AppRun
# (packaging/linux/AppRun; see the comment there for why).
#
#   packaging/linux/repack-appimage.sh target/packager/summer-camp_0.1.0_x86_64.AppImage
#
# Repacks with the linuxdeploy-plugin-appimage that cargo-packager already
# downloaded and used for the original, so it fetches nothing. Override with
# APPIMAGE_PLUGIN=/path/to/linuxdeploy-plugin-appimage.AppImage.
set -euo pipefail

image=$(readlink -f "$1")
root=$(cd "$(dirname "$0")/../.." && pwd)
plugin=${APPIMAGE_PLUGIN:-$HOME/.cache/.cargo-packager/AppImage/linuxdeploy-plugin-appimage.AppImage}
[[ -x "$plugin" ]] || { echo "repack-appimage: $plugin not found; run cargo packager -f appimage first" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$work" && "$image" --appimage-extract >/dev/null)

install -m 0755 "$root/packaging/linux/AppRun" "$work/squashfs-root/AppRun"

# Write next to the original, then replace it, so a failure leaves it intact.
(cd "$work" && OUTPUT="$image.new" ARCH=${ARCH:-$(uname -m)} APPIMAGE_EXTRACT_AND_RUN=1 \
  "$plugin" --appdir squashfs-root >/dev/null)
mv "$image.new" "$image"
echo "repacked $image"
