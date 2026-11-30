#!/usr/bin/env bash
# CI only: adjust Packager.toml for macOS signing before `cargo packager`.
#
# With APPLE_SIGNING_IDENTITY set (e.g. "Developer ID Application: Name (TEAMID)")
# cargo-packager signs the bundle with it, importing APPLE_CERTIFICATE (base64
# .p12) + APPLE_CERTIFICATE_PASSWORD into a temporary keychain, and notarizes
# when APPLE_ID + APPLE_PASSWORD + APPLE_TEAM_ID (or APPLE_API_KEY +
# APPLE_API_ISSUER + APPLE_API_KEY_PATH) are present.
#
# Without it the .app is ad-hoc signed by packaging/macos/adhoc-sign.sh just
# before the .dmg is made. Apple Silicon refuses to run unsigned code at all;
# an ad-hoc signature turns "is damaged" into the usual "unidentified
# developer" prompt, which users can get past from System Settings.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  python3 - "$APPLE_SIGNING_IDENTITY" <<'PY'
import sys, json
p = "Packager.toml"
s = open(p).read()
s = s.replace("[macos]\n", "[macos]\nsigning-identity = %s\n" % json.dumps(sys.argv[1]), 1)
open(p, "w").write(s)
PY
  echo "macOS: signing with the configured Developer ID"
else
  # Top-level keys must precede the first table, so prepend.
  printf 'before-each-package-command = "bash packaging/macos/adhoc-sign.sh"\n%s\n' "$(cat Packager.toml)" > Packager.toml
  echo "macOS: no signing identity; the .app will be ad-hoc signed"
fi
