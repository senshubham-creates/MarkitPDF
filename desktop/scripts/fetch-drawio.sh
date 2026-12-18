#!/usr/bin/env bash
# Downloads the draw.io diagram editor (Apache-2.0, https://github.com/jgraph/drawio)
# into desktop/drawio/. MarkitPDF runs it offline from there for the "Diagram"
# button on notes; the release builds copy this folder into the app.
# Usage: scripts/fetch-drawio.sh [tag]     (default: the version below)
set -euo pipefail

TAG="${1:-${DRAWIO_TAG:-v33.0.3}}"
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
echo "Downloading draw.io $TAG"
git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$TAG" \
  https://github.com/jgraph/drawio "$tmp/drawio"

web="$tmp/drawio/src/main/webapp"
# Left out: the server side, the unminified sources (only used with dev=1),
# the cloud-storage pages, the offline web-app worker and source maps.
rm -rf "$web/WEB-INF" "$web/META-INF" "$web/connect" \
  "$web/js/diagramly" "$web/js/grapheditor" "$web/mxgraph/src" \
  "$web/js/integrate.min.js" "$web/js/embed.dev.js" \
  "$web"/service-worker.js* "$web"/workbox-*.js* \
  "$web/teams.html" "$web/onedrive3.html" "$web/monday-app-association.json"
find "$web" -name '*.map' -delete

rm -rf drawio
mv "$web" drawio
cp "$tmp/drawio/LICENSE" drawio/LICENSE
cp "$tmp/drawio/VERSION" drawio/VERSION
echo "$TAG" > drawio/TAG
echo "draw.io $(cat drawio/VERSION) is in $(pwd)/drawio ($(du -sh drawio | cut -f1))"
