#!/usr/bin/env bash
# Print the CHANGELOG.md section for one version, e.g. scripts/release-notes.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."
version=${1:?usage: release-notes.sh <version>}
notes=$(awk -v v="$version" '
  index($0, "## [" v "]") == 1 { on = 1; next }
  on && /^## \[/ { exit }
  on && /^\[[^]]+\]: / { exit }
  on { print }
' CHANGELOG.md)
if [ -z "${notes//[$'\n ']/}" ]; then
  echo "CHANGELOG.md has no notes for $version" >&2
  exit 1
fi
printf '%s\n' "$notes"
