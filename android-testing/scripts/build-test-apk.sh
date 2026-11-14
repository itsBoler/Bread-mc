#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# build-test-apk.sh - build the minimal validation APK without Gradle.
#
#   scripts/build-test-apk.sh
#
# Uses aapt2 + d8 + apksigner directly so the build takes ~5 seconds and
# needs no network access or Gradle dependency resolution.
#
# Output: tests/testdata/app-debug.apk
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HARNESS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

TESTDATA="$HARNESS_DIR/tests/testdata"
BUILD="$TESTDATA/build"
OUT_APK="$TESTDATA/app-debug.apk"

export ANDROID_HOME ANDROID_SDK_ROOT
BT="$(build_tools_dir)"
[ -d "$BT" ] || die "build-tools not found - run scripts/setup.sh"
ANDROID_JAR="$(sdk_path platforms/android-34/android.jar)"
[ -f "$ANDROID_JAR" ] || die "android.jar not found at $ANDROID_JAR"

AAPT2="$BT/aapt2"
D8="$BT/d8"
ZIPALIGN="$BT/zipalign"
APKSIGNER="$BT/apksigner"

export JAVA_HOME="$(android_java_home)"
[ -x "$JAVA_HOME/bin/javac" ] || die "no JDK found"

section "Building validation APK"
log "build-tools : $BT"
log "java        : $("$JAVA_HOME/bin/javac" -version 2>&1)"

rm -rf "$BUILD"
mkdir -p "$BUILD/gen" "$BUILD/classes" "$BUILD/dex" "$BUILD/res"

# --- 1. compile resources ----------------------------------------------------
log "aapt2 compile"
"$AAPT2" compile --dir "$TESTDATA/res" -o "$BUILD/res/compiled.zip" || die "aapt2 compile failed"

# --- 2. link resources + generate R.java -------------------------------------
log "aapt2 link"
"$AAPT2" link \
  -o "$BUILD/res/resources.apk" \
  -I "$ANDROID_JAR" \
  --manifest "$TESTDATA/AndroidManifest.xml" \
  --java "$BUILD/gen" \
  --min-sdk-version 24 \
  --target-sdk-version 34 \
  "$BUILD/res/compiled.zip" || die "aapt2 link failed"

# --- 3. compile java ---------------------------------------------------------
log "javac"
find "$BUILD/gen" "$TESTDATA/src" -name '*.java' >"$BUILD/sources.txt"
[ -s "$BUILD/sources.txt" ] || die "no java sources found"
"$JAVA_HOME/bin/javac" \
  -source 8 -target 8 \
  -nowarn \
  -bootclasspath "$ANDROID_JAR" \
  -d "$BUILD/classes" \
  @"$BUILD/sources.txt" 2>&1 | grep -v -E "bootstrap class path|source value 8|target value 8|deprecat" || true

[ -d "$BUILD/classes/com" ] || die "javac produced no classes"

# --- 4. dex ------------------------------------------------------------------
log "d8"
mapfile -t CLASS_FILES < <(find "$BUILD/classes" -name '*.class' | sort)
[ "${#CLASS_FILES[@]}" -gt 0 ] || die "no .class files to dex"
"$D8" --lib "$ANDROID_JAR" --min-api 24 --output "$BUILD/dex" "${CLASS_FILES[@]}" \
  || die "d8 failed (see the error above; d8 8.2.2 can fail on some JDK 21+ class files)"
[ -f "$BUILD/dex/classes.dex" ] || die "classes.dex not produced"

# --- 5. package --------------------------------------------------------------
log "packaging"
cp "$BUILD/res/resources.apk" "$BUILD/app-unsigned.apk"
python3 - "$BUILD/app-unsigned.apk" "$BUILD/dex/classes.dex" <<'PY'
import sys, zipfile
apk, dex = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk, "a", zipfile.ZIP_DEFLATED) as z:
    z.write(dex, "classes.dex")
print("classes.dex added")
PY

# --- 6. align ----------------------------------------------------------------
log "zipalign"
"$ZIPALIGN" -f 4 "$BUILD/app-unsigned.apk" "$BUILD/app-aligned.apk" || die "zipalign failed"

# --- 7. sign -----------------------------------------------------------------
# The keystore lives OUTSIDE the build directory on purpose: if it were
# regenerated on every build the APK signature would change and reinstalling
# over an existing app would fail with INSTALL_FAILED_UPDATE_INCOMPATIBLE.
KEYSTORE="$TESTDATA/debug.keystore"
if [ ! -f "$KEYSTORE" ]; then
  log "generating debug keystore (kept at $KEYSTORE so signatures stay stable)"
  "$JAVA_HOME/bin/keytool" -genkeypair \
    -keystore "$KEYSTORE" \
    -storepass android -keypass android \
    -alias androiddebugkey \
    -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=BREAD Android Debug,O=BREAD,C=US" >/dev/null 2>&1 \
    || die "keytool failed"
fi

log "apksigner"
"$APKSIGNER" sign \
  --ks "$KEYSTORE" --ks-pass pass:android --key-pass pass:android \
  --out "$OUT_APK" "$BUILD/app-aligned.apk" || die "apksigner failed"

"$APKSIGNER" verify "$OUT_APK" >/dev/null 2>&1 && ok "signature verified" || warn "signature verification failed"

ok "built $OUT_APK ($(du -h "$OUT_APK" | cut -f1))"

# --- report detected package/activity ---------------------------------------
"$AAPT2" dump badging "$OUT_APK" 2>/dev/null | sed -n -E \
  "s/^(package: name='[^']+'.*|launchable-activity: name='[^']+'.*)$/  \1/p" | head -2
