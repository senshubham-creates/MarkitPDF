#!/usr/bin/env bash
# Downloads the PDFium library for this computer into desktop/pdfium/.
# MarkitPDF finds it there when you run `cargo run` from the desktop folder.
# Usage: scripts/fetch-pdfium.sh [platform]   (platform: mac-arm64, mac-x64, linux-x64, linux-arm64, win-x64;
#   for an iPad ios-device-arm64, ios-simulator-arm64, in folders of their own)
set -euo pipefail

TAG="${PDFIUM_TAG:-chromium/8218}"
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
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL --retry 3 -o "$tmp/pdfium.tgz" "$url"
scripts/verify.sh "$tmp/pdfium.tgz" "${TAG//\//-}/pdfium-$platform.tgz"
into=pdfium
[[ "$platform" == ios-* ]] && into="pdfium-$platform"
rm -rf "$into" && mkdir -p "$into"
tar xzf - -C "$into" < "$tmp/pdfium.tgz"
echo "PDFium $(grep -E '^BUILD=' "$into/VERSION" | cut -d= -f2) is in $(pwd)/$into"
