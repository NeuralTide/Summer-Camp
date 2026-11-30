#!/usr/bin/env bash
# Copy the workspace version (Cargo.toml [workspace.package].version, as
# camp-app inherits it) into Packager.toml and the AppStream metainfo.
#   packaging/sync-version.sh          rewrite both files
#   packaging/sync-version.sh --check  exit 1 if either is out of date (CI)
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(cargo metadata --no-deps --format-version 1 \
  | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "camp-app"))')

metainfo=packaging/linux/io.github.neuraltide.SummerCamp.metainfo.xml
packager_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Packager.toml)
metainfo_version=$(sed -n 's/.*<release version="\([^"]*\)".*/\1/p' "$metainfo" | head -n1)

if [[ "${1:-}" == "--check" ]]; then
  status=0
  [[ "$packager_version" == "$version" ]] || { echo "Packager.toml has $packager_version, workspace has $version" >&2; status=1; }
  [[ "$metainfo_version" == "$version" ]] || { echo "$metainfo newest release is $metainfo_version, workspace has $version" >&2; status=1; }
  [[ $status == 0 ]] && echo "packaging versions match $version"
  exit $status
fi

sed -i.bak "s/^version = \".*\"$/version = \"$version\"/" Packager.toml && rm Packager.toml.bak
if [[ "$metainfo_version" != "$version" ]]; then
  # Newest release goes first; keep the history below it.
  sed -i.bak "s|  <releases>|  <releases>\n    <release version=\"$version\" date=\"$(date -u +%F)\"/>|" "$metainfo" && rm "$metainfo.bak"
fi
echo "packaging set to $version"
