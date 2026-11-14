#!/usr/bin/env bash
# =============================================================================
# BREAD — Android APK build (script-only pipeline, ADR-0001).
#
# Builds the BREAD NativeActivity APK from the Rust cdylib:
#   cargo build (per ABI) -> aapt2 link -> zipalign -> apksigner (debug key)
#
# Usage:
#   scripts/build-android.sh                 # build both ABIs
#   scripts/build-android.sh x86_64          # AVD/emulator leg only (default if omitted: both)
#   scripts/build-android.sh arm64 x86_64
#
# Outputs: out/bread-<abi>-debug.apk (+ .idsig) and prints each sha256.
# The script is idempotent; out/ is gitignored.
#
# Reproducibility: staging timestamps are pinned to a fixed epoch so identical
# source trees produce identical APKs; the script reports the resulting hashes
# rather than claiming bit-identity it did not measure.
# =============================================================================
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

SDK="${ANDROID_HOME:-$HOME/android-sdk}"
BUILD_TOOLS="${BUILD_TOOLS:-$SDK/build-tools/34.0.0}"
ANDROID_JAR="${ANDROID_JAR:-$SDK/platforms/android-34/android.jar}"
NDK_VERSION="${NDK_VERSION:-28.2.13676358}"
NDK="${ANDROID_NDK_HOME:-$SDK/ndk/$NDK_VERSION}"
MIN_SDK_CLANG_API=26

AAPT2="$BUILD_TOOLS/aapt2"
ZIPALIGN="$BUILD_TOOLS/zipalign"
APKSIGNER="$BUILD_TOOLS/apksigner"

for tool in "$AAPT2" "$ZIPALIGN" "$APKSIGNER"; do
  [ -x "$tool" ] || { echo "missing build tool: $tool (set BUILD_TOOLS or install build-tools;34.0.0)" >&2; exit 2; }
done
[ -f "$ANDROID_JAR" ] || { echo "missing android.jar: $ANDROID_JAR" >&2; exit 2; }
[ -d "$NDK" ] || { echo "missing NDK: $NDK (install ndk;$NDK_VERSION via sdkmanager)" >&2; exit 2; }

if [ "$#" -eq 0 ]; then ABIS=(arm64 x86_64); else ABIS=("$@"); fi

mkdir -p out

# Deterministic staging epoch (2009-02-13T23:31:30Z, the zip "epoch of yore").
STAMP='2009-02-13 23:31:30 UTC'

# Pinned debug keystore — generated once, reused; debug only, never for release.
KEYSTORE="out/bread-debug.keystore"
if [ ! -f "$KEYSTORE" ]; then
  echo "[keystore] generating debug keystore at $KEYSTORE"
  keytool -genkeypair -keystore "$KEYSTORE" -storepass android -keypass android \
    -alias bread-debug -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=BREAD Debug, O=BREAD, C=US" >/dev/null
fi

build_abi() {
  local ABI="$1"
  local RUST_TARGET JNI_DIR CLANG
  case "$ABI" in
    arm64)  RUST_TARGET="aarch64-linux-android"; JNI_DIR="arm64-v8a"; CLANG="aarch64-linux-android${MIN_SDK_CLANG_API}-clang" ;;
    x86_64) RUST_TARGET="x86_64-linux-android";  JNI_DIR="x86_64";    CLANG="x86_64-linux-android${MIN_SDK_CLANG_API}-clang"  ;;
    *) echo "unknown ABI: $ABI (want arm64 or x86_64)" >&2; exit 2 ;;
  esac

  local CLANG_PATH="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/$CLANG"
  [ -x "$CLANG_PATH" ] || { echo "missing NDK clang: $CLANG_PATH" >&2; exit 2; }

  echo "=== [$ABI] cargo build --release --target $RUST_TARGET ==="
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android${MIN_SDK_CLANG_API}-clang" \
  CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android${MIN_SDK_CLANG_API}-clang" \
    cargo build --release --target "$RUST_TARGET" -p bread-android

  local SO="target/$RUST_TARGET/release/libbread_android.so"
  [ -f "$SO" ] || { echo "missing output: $SO" >&2; exit 2; }

  local STAGE="out/staging-$ABI"
  rm -rf "$STAGE"
  mkdir -p "$STAGE/lib/$JNI_DIR" "$STAGE/assets"
  cp "$SO" "$STAGE/lib/$JNI_DIR/libbread_android.so"
  # BREAD's own synthetic fixtures (no Mojang content in any BREAD APK).
  # The whole tree is copied so biome definitions, colour maps and PBR
  # texture sets travel with the atlas/table rather than being dropped.
  cp -R "$REPO_ROOT/tests/reference/assets/fixtures" "$STAGE/assets/"

  cat > "$STAGE/AndroidManifest.xml" <<'MANIFEST'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="com.bread.engine"
    android:versionCode="1"
    android:versionName="0.1.0">
    <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="34" />
    <uses-feature android:name="android.hardware.vulkan.level" android:version="1" android:required="false" />
    <application
        android:label="BREAD"
        android:icon="@android:drawable/sym_def_app_icon"
        android:appCategory="game"
        android:hasCode="false"
        android:debuggable="true">
        <activity
            android:name="android.app.NativeActivity"
            android:theme="@android:style/Theme.Material.NoActionBar.Fullscreen"
            android:configChanges="orientation|screenSize|screenLayout|keyboardHidden|uiMode|navigation"
            android:launchMode="singleTask"
            android:exported="true">
            <meta-data android:name="android.app.lib_name" android:value="bread_android" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
MANIFEST

  # Pin all staging timestamps for deterministic archives.
  find "$STAGE" -exec touch -h -d "$STAMP" {} +

  local UNSIGNED="out/bread-$ABI-debug-unaligned.apk"
  local ALIGNED="out/bread-$ABI-debug-aligned.apk"
  local FINAL="out/bread-$ABI-debug.apk"
  rm -f "$UNSIGNED" "$ALIGNED" "$FINAL"

  echo "=== [$ABI] aapt2 link (manifest -> binary XML + assets) ==="
  "$AAPT2" link -I "$ANDROID_JAR" \
    --manifest "$STAGE/AndroidManifest.xml" \
    -A "$STAGE/assets" \
    -o "$UNSIGNED" \
    --min-sdk-version 26 --target-sdk-version 34

  echo "=== [$ABI] inject native lib (stored, page-aligned) ==="
  command -v zip >/dev/null || { echo "missing zip(1)" >&2; exit 2; }
  # .so entries stay uncompressed (-0) so the loader can mmap them after 4K alignment.
  (cd "$STAGE" && find lib -type f | LC_ALL=C sort | zip -X -q -0 "$REPO_ROOT/$UNSIGNED" -@)

  "$ZIPALIGN" -p -f 4 "$UNSIGNED" "$ALIGNED"
  "$APKSIGNER" sign --ks "$KEYSTORE" --ks-pass pass:android --out "$FINAL" "$ALIGNED"
  rm -f "$UNSIGNED" "$ALIGNED"
  rm -rf "$STAGE"

  echo "=== [$ABI] verify ==="
  "$APKSIGNER" verify --verbose "$FINAL" | sed 's/^/    /'
  echo "=== [$ABI] asset provenance audit ==="
  "$REPO_ROOT/scripts/verify-apk-assets.sh" "$FINAL" | sed 's/^/    /'
  echo "    badging: $("$AAPT2" dump badging "$FINAL" | head -1)"
  echo "    native-code: $("$AAPT2" dump badging "$FINAL" | grep -o "native-code:[^)]*)" | head -1)"
  echo "[$ABI] sha256: $(sha256sum "$FINAL" | cut -d' ' -f1)  $FINAL"
}

for ABI in "${ABIS[@]}"; do
  build_abi "$ABI"
done

echo
echo "Done. APKs in out/. Install with: adb install -r out/bread-arm64-debug.apk"
