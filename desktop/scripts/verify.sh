#!/usr/bin/env bash
# Checks a download against scripts/checksums.txt, and deletes it if it isn't
# the expected file.
# Usage: scripts/verify.sh <file> <its name in checksums.txt>
set -euo pipefail

want="$(awk -v n="$2" '$2 == n { print $1 }' "$(dirname "$0")/checksums.txt")"
if command -v sha256sum >/dev/null; then got=$(sha256sum "$1"); else got=$(shasum -a 256 "$1"); fi
# (Windows' sha256sum puts a backslash before the sum of some paths.)
got="${got%% *}"
if [[ -z "$want" || "${got#\\}" != "$want" ]]; then
  rm -f "$1"
  echo "$2 isn't the expected file (scripts/checksums.txt)" >&2
  exit 1
fi
