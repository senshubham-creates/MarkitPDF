#!/usr/bin/env bash
# Downloads the reading voice, Supertonic 3 by Supertone (about 130 MB), into
# desktop/voice/. MarkitPDF reads aloud with it offline; the release builds
# copy this folder into the app. Its licence is packaging/voice/LICENSE.
# Also the engine that speaks with it (sherpa-onnx), which the build takes from
# desktop/voice-engine/ (see .cargo/config.toml). Both are checked first.
# Usage: scripts/fetch-voice.sh [engine]   (engine: osx-arm64, osx-x64, linux-x64,
#   linux-aarch64, win-x64, win-arm64, ios; default: for this computer)
set -euo pipefail

NAME="sherpa-onnx-supertonic-3-tts-int8-2026-05-11"
ENGINE="v2.0.4" # as in Cargo.lock
cd "$(dirname "$0")/.."

platform="${1:-}"
if [[ -z "$platform" ]]; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) platform=osx-arm64 ;;
    Darwin-x86_64) platform=osx-x64 ;;
    Linux-x86_64) platform=linux-x64 ;;
    Linux-aarch64) platform=linux-aarch64 ;;
    *) echo "Unknown platform $(uname -s)-$(uname -m); pass one, e.g. osx-arm64" >&2; exit 1 ;;
  esac
fi
release="$ENGINE"
case "$platform" in
  ios) release=xcframework engine="sherpa-onnx-$ENGINE-ios-shared-onnxruntime-static.xcframework.zip" ;;
  win-*) engine="sherpa-onnx-$ENGINE-$platform-static-MT-Release-lib.tar.bz2" ;;
  *) engine="sherpa-onnx-$ENGINE-$platform-static-lib.tar.bz2" ;;
esac

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
echo "Downloading the Supertonic 3 voice"
curl -fsSL --retry 3 -o "$tmp/voice.tar.bz2" \
  "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/$NAME.tar.bz2"
scripts/verify.sh "$tmp/voice.tar.bz2" "$NAME.tar.bz2"
(cd "$tmp" && tar xjf voice.tar.bz2)
rm -rf voice
mkdir voice
mv "$tmp/$NAME"/*.onnx "$tmp/$NAME"/*.bin "$tmp/$NAME/tts.json" voice/
cp packaging/voice/LICENSE packaging/voice/NOTICE.txt voice/
echo "The voice is in $(pwd)/voice ($(du -sh voice | cut -f1))"

echo "Downloading the voice engine"
curl -fsSL --retry 3 -o "$tmp/$engine" \
  "https://github.com/k2-fsa/sherpa-onnx/releases/download/$release/$engine"
scripts/verify.sh "$tmp/$engine" "$engine"
mkdir -p voice-engine
mv "$tmp/$engine" voice-engine/
# (Its library also goes into the iPad app.)
if [[ "$platform" == ios ]]; then
  rm -rf voice-engine/SherpaOnnxC.xcframework
  unzip -q "voice-engine/$engine" -d voice-engine
fi
echo "The voice engine is in $(pwd)/voice-engine"
