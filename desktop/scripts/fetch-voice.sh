#!/usr/bin/env bash
# Downloads the reading voice, Supertonic 3 by Supertone (about 130 MB), into
# desktop/voice/. MarkitPDF reads aloud with it offline; the release builds
# copy this folder into the app. Its licence is packaging/voice/LICENSE.
# Usage: scripts/fetch-voice.sh
set -euo pipefail

NAME="sherpa-onnx-supertonic-3-tts-int8-2026-05-11"
SHA256="82fa96f91c4ef8abaae3a14a3f4153facf88bed821d1f7331cec2700f432c427"
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
echo "Downloading the Supertonic 3 voice"
curl -fsSL --retry 3 -o "$tmp/voice.tar.bz2" \
  "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/$NAME.tar.bz2"
if command -v sha256sum >/dev/null; then sum=$(sha256sum "$tmp/voice.tar.bz2"); else sum=$(shasum -a 256 "$tmp/voice.tar.bz2"); fi
if [[ "${sum%% *}" != "$SHA256" ]]; then
  echo "The download isn't the expected file" >&2
  exit 1
fi
(cd "$tmp" && tar xjf voice.tar.bz2)
rm -rf voice
mkdir voice
mv "$tmp/$NAME"/*.onnx "$tmp/$NAME"/*.bin "$tmp/$NAME/tts.json" voice/
cp packaging/voice/LICENSE packaging/voice/NOTICE.txt voice/
echo "The voice is in $(pwd)/voice ($(du -sh voice | cut -f1))"
