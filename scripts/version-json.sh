#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Prints version.json for an APK, which the opt-in updater of the GitHub
# build reads (crates/app/src/update.rs):
#   scripts/version-json.sh APK DOWNLOAD_URL [NOTES]
# Version name and code come from FLEXWORMHOLE_VERSION_NAME/_CODE, else
# from scripts/version.sh.
set -euo pipefail
apk="$1" url="$2" notes="${3:-}"
if [ -z "${FLEXWORMHOLE_VERSION_CODE:-}" ]; then
    { read -r FLEXWORMHOLE_VERSION_NAME; read -r FLEXWORMHOLE_VERSION_CODE; } < <("$(dirname "$0")/version.sh")
fi
sha="$(sha256sum "$apk" | cut -d' ' -f1)"
python3 -c 'import json, sys; print(json.dumps({"versionName": sys.argv[1], "versionCode": int(sys.argv[2]), "apk": sys.argv[3], "sha256": sys.argv[4], "notes": sys.argv[5]}, indent=2))' \
    "$FLEXWORMHOLE_VERSION_NAME" "$FLEXWORMHOLE_VERSION_CODE" "$url" "$sha" "$notes"
