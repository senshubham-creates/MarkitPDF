#!/usr/bin/env bash
# Downloads the PDFium library for this computer into desktop/pdfium/.
# MarkitPDF finds it there when you run `cargo run` from the desktop folder.
# Usage: scripts/fetch-pdfium.sh [platform]   (platform: mac-arm64, mac-x64, linux-x64, linux-arm64)
set -euo pipefail

TAG="${PDFIUM_TAG:-chromium/8206}"
cd "$(dirname "$0")/.."

platform="${1:-}"
if [[ -z "$platform" ]]; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) platform=mac-arm64 ;;
    Darwin-x86_64) platform=mac-x64 ;;
    Linux-x86_64) platform=linux-x64 ;;
    Linux-aarch64) platform=linux-arm64 ;;
    *) echo "Unknown platform $(uname -s)-$(uname -m); pass one, e.g. mac-arm64" >&2; exit 1 ;;
  esac
fi

url="https://github.com/bblanchon/pdfium-binaries/releases/download/${TAG//\//%2F}/pdfium-${platform}.tgz"
echo "Downloading $url"
rm -rf pdfium && mkdir -p pdfium
curl -fsSL "$url" | tar xz -C pdfium
echo "PDFium $(grep -E '^BUILD=' pdfium/VERSION | cut -d= -f2) is in $(pwd)/pdfium"
