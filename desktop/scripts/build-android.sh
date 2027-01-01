#!/usr/bin/env bash
# Builds the Android app: dist/MarkitPDF-android.apk
#
# Needs the Android SDK (ANDROID_HOME) with NDK 28.2.13676358, JDK 17 or
# newer, Gradle 8.13 or newer, and the Rust target of each phone type built.
#
# Usage: scripts/build-android.sh [abi…]
#   abi: arm64-v8a (default: nearly every phone), x86_64 (the emulator)
#
# MARKITPDF_KEYSTORE and MARKITPDF_KEYSTORE_PASSWORD sign the build with your
# own key (see android/app/build.gradle.kts); MARKITPDF_BUILD is its number.
set -euo pipefail
cd "$(dirname "$0")/.."

: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK folder}"
TAG="${PDFIUM_TAG:-chromium/8218}"
MIN_SDK=28
NDK="$ANDROID_HOME/ndk/28.2.13676358"
BIN=$(echo "$NDK"/toolchains/llvm/prebuilt/*/bin)
# Slower to build, but smaller to download.
export CARGO_PROFILE_RELEASE_LTO="${CARGO_PROFILE_RELEASE_LTO:-fat}"
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS="${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-1}"
[[ $# -gt 0 ]] || set -- arm64-v8a

LIBS=android/app/src/main/jniLibs
rm -rf "$LIBS"
for abi in "$@"; do
  case "$abi" in
    arm64-v8a) triple=aarch64-linux-android; pdfium=android-arm64 ;;
    x86_64) triple=x86_64-linux-android; pdfium=android-x64 ;;
    *) echo "Unknown phone type $abi" >&2; exit 1 ;;
  esac
  rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"

  env_name=${triple//-/_}
  export "CC_$env_name=$BIN/$triple$MIN_SDK-clang"
  export "CXX_$env_name=$BIN/$triple$MIN_SDK-clang++"
  export "AR_$env_name=$BIN/llvm-ar"
  export "CARGO_TARGET_$(tr a-z A-Z <<<"$env_name")_LINKER=$BIN/$triple$MIN_SDK-clang"
  # A library here, though a program on Windows and macOS.
  cargo rustc --release --lib --crate-type cdylib --target "$triple"

  mkdir -p "$LIBS/$abi"
  cp "target/$triple/release/libmarkitpdf.so" "$LIBS/$abi/"
  got="target/pdfium-$pdfium-${TAG//\//-}"
  if [[ ! -f "$got/lib/libpdfium.so" ]]; then
    mkdir -p "$got"
    curl -fsSL --retry 3 -o "$got/pdfium.tgz" \
      "https://github.com/bblanchon/pdfium-binaries/releases/download/${TAG//\//%2F}/pdfium-$pdfium.tgz"
    scripts/verify.sh "$got/pdfium.tgz" "${TAG//\//-}/pdfium-$pdfium.tgz"
    tar xzf "$got/pdfium.tgz" -C "$got"
  fi
  cp "$got/lib/libpdfium.so" "$LIBS/$abi/"
done

gradle --console=plain -p android :app:assembleRelease
mkdir -p dist
cp android/app/build/outputs/apk/release/app-release.apk dist/MarkitPDF-android.apk
echo "Built $(pwd)/dist/MarkitPDF-android.apk"
