#!/usr/bin/env bash
# Downloads what the iPad app needs: PDFium, the reading voice with its
# engine, and draw.io.
# Usage: scripts/fetch-ipad.sh [device|simulator]
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/fetch-pdfium.sh "ios-${1:-device}-arm64"
scripts/fetch-voice.sh ios
[[ -f drawio/index.html ]] || scripts/fetch-drawio.sh
