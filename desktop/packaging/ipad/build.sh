#!/usr/bin/env bash
# What Xcode runs to make the iPad app (see project.pbxproj): builds the Rust
# code, and puts it into the .app with what it needs. Xcode signs the result.
# scripts/fetch-ipad.sh has to have run first.
set -euo pipefail
app="$TARGET_BUILD_DIR/$WRAPPER_NAME"
sign_parts() {
  for f in "$app"/Frameworks/*.framework; do
    codesign --force --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" --timestamp=none "$f"
  done
}

# Made before, and only to be signed again (scripts/install-ipad.sh).
if [[ -n "${MARKITPDF_BUILT:-}" ]]; then
  rsync -a --exclude /Info.plist --exclude PkgInfo --exclude _CodeSignature "$MARKITPDF_BUILT/" "$app/"
  sign_parts
  exit
fi
cd "$SRCROOT/../.."

if [[ "$PLATFORM_NAME" == iphonesimulator ]]; then
  target=aarch64-apple-ios-sim pdfium=pdfium-ios-simulator-arm64 slice=ios-arm64_x86_64-simulator platform=iossim
else
  target=aarch64-apple-ios pdfium=pdfium-ios-device-arm64 slice=ios-arm64 platform=ios
fi
engine=voice-engine/SherpaOnnxC.xcframework
for need in "$pdfium" "$engine" voice/voice.bin drawio/index.html; do
  [[ -e "$need" ]] || { echo "error: $need is missing: run scripts/fetch-ipad.sh"; exit 1; }
done

# (Without Xcode's own settings, which would also reach the parts of the build
# that run on the Mac.)
PATH="$PATH:$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin"
cargo="$(command -v cargo)" || { echo "error: install Rust from https://rustup.rs"; exit 1; }
env -i HOME="$HOME" PATH="${cargo%/*}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
  DEVELOPER_DIR="$DEVELOPER_DIR" IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" \
  cargo build --release --locked --target "$target"

mkdir -p "$app/Frameworks"
# From the iPadOS 27 kit on, the system refuses to start apps that open their
# window the older way, as the window library here (winit 0.30) does. Apps made
# with kit 26 may, so this one says that it was.
xcrun vtool -set-build-version "$platform" "$IPHONEOS_DEPLOYMENT_TARGET" 26.0 -replace \
  -output "$TARGET_BUILD_DIR/$EXECUTABLE_PATH" "target/$target/release/markitpdf"
chmod +x "$TARGET_BUILD_DIR/$EXECUTABLE_PATH"

rsync -a --delete "$pdfium/lib/pdfium.framework" "$app/Frameworks/"
rsync -a --delete --exclude Headers --exclude Modules "$engine/$slice/SherpaOnnxC.framework" "$app/Frameworks/"
rsync -a --delete voice drawio "$app/"
cp "$pdfium/LICENSE" "$app/PDFium-LICENSE.txt"
sign_parts
