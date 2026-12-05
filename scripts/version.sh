#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Prints the app version for the current commit as two lines,
# versionName and versionCode, derived from the last tag vMAJOR.MINOR.PATCH:
#
#   at the tag itself:   0.2.0                 code  200000
#   7 commits later:     0.2.0-7-gabc1234      code  200007
#   no tag yet:          0.1.0-<n>-g<sha>      code  100000 + n
#
# versionCode = MAJOR*10000000 + MINOR*100000 + PATCH*1000 + commits since
# the tag (at most 999), so every build of main installs over the last
# release, and the next release installs over every snapshot before it.
set -euo pipefail
cd "$(dirname "$0")/.."

describe="$(git describe --tags --match 'v[0-9]*.[0-9]*.[0-9]*' --long 2>/dev/null || true)"
if [ -n "$describe" ]; then
    # v0.2.0-7-gabc1234
    tag="${describe%-*-g*}"
    rest="${describe#"$tag"-}"
    commits="${rest%%-*}"
    sha="${rest#*-g}"
    version="${tag#v}"
else
    version="0.1.0"
    commits="$(git rev-list --count HEAD)"
    sha="$(git rev-parse --short=7 HEAD)"
fi

IFS=. read -r major minor patch <<<"$version"
n=$(( commits > 999 ? 999 : commits ))
code=$(( major * 10000000 + minor * 100000 + patch * 1000 + n ))
if [ "$commits" -eq 0 ]; then
    echo "$version"
else
    echo "$version-$commits-g$sha"
fi
echo "$code"
