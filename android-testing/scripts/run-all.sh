#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# run-all.sh - the single command that runs the whole workflow.
#
#   scripts/run-all.sh                          # build the validation APK, test it
#   scripts/run-all.sh path/to/app.apk          # test an existing APK
#   scripts/run-all.sh --no-build --no-emulator # reuse a running emulator
#
# Workflow:
#   BUILD APK -> START EMULATOR -> WAIT FOR BOOT -> INSTALL APK
#   -> LAUNCH APPLICATION -> RUN AUTOMATED TESTS -> CAPTURE SCREENSHOTS
#   -> COLLECT LOGS -> ANALYZE RESULTS -> REPORT
#
# Exit code 0 only when the emulator booted, the APK installed, every test
# passed and no crash signature was found in logcat.
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HARNESS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

APK=""
DO_BUILD=1
DO_START=1
DO_STOP=0
KEEP_EMULATOR=1

while [ $# -gt 0 ]; do
  case "$1" in
    --no-build)    DO_BUILD=0; shift ;;
    --no-emulator) DO_START=0; shift ;;
    --stop)        DO_STOP=1; shift ;;
    -h|--help)
      sed -n '2,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    -*) die "unknown option: $1" ;;
    *)  [ -z "$APK" ] && { APK="$1"; shift; } || die "unexpected argument: $1" ;;
  esac
done

ensure_dirs
RUN_ID="$(date +%Y%m%d-%H%M%S)"
RUN_DIR="$REPORTS_DIR/run-$RUN_ID"
mkdir -p "$RUN_DIR"

export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"

PIPELINE_START=$(date +%s)
STEP_RESULTS=()

record() {
  STEP_RESULTS+=("$1|$2")
  if [ "$2" = "OK" ]; then ok "$1"; else err "$1"; fi
}

echo "$C_BOLD"
cat <<'BANNER'
+---------------------------------------------------+
|  BREAD  Android Emulator Test Harness             |
|  build -> boot -> install -> test -> logs -> report|
+---------------------------------------------------+
BANNER
echo "$C_RESET"

# --- 1. BUILD APK ------------------------------------------------------------
section "1/8  BUILD APK"
if [ -n "$APK" ] && [ -f "$APK" ]; then
  log "using supplied APK: $APK"
  record "build apk (supplied)" "OK"
elif [ "$DO_BUILD" = "1" ]; then
  if "$SCRIPT_DIR/build-test-apk.sh" 2>&1 | tee "$RUN_DIR/build.log"; then
    APK="$HARNESS_DIR/tests/testdata/app-debug.apk"
    record "build apk" "OK"
  else
    record "build apk" "FAIL"
    die "APK build failed - see $RUN_DIR/build.log"
  fi
else
  die "no APK supplied and --no-build was given"
fi

# --- 2. START EMULATOR -------------------------------------------------------
section "2/8  START EMULATOR"
if [ "$DO_START" = "1" ]; then
  if "$SCRIPT_DIR/start-emulator.sh" 2>&1 | tee "$RUN_DIR/start-emulator.log"; then
    record "start emulator" "OK"
  else
    record "start emulator" "FAIL"
    die "emulator failed to start - see $RUN_DIR/start-emulator.log"
  fi
else
  emulator_running || die "--no-emulator given but no emulator is running"
  record "start emulator (reused)" "OK"
fi

# --- 3. WAIT FOR BOOT --------------------------------------------------------
section "3/8  WAIT FOR BOOT"
if wait_for_boot "$BOOT_TIMEOUT_SECONDS"; then
  record "wait for boot" "OK"
else
  record "wait for boot" "FAIL"
  die "Android did not finish booting"
fi

# --- 4. INSTALL APK ----------------------------------------------------------
section "4/8  INSTALL APK"
INSTALL_OUT="$("$SCRIPT_DIR/install-apk.sh" "$APK" 2>&1 | tee "$RUN_DIR/install.log")"
if printf '%s\n' "$INSTALL_OUT" | grep -q "^PACKAGE="; then
  APP_PKG="$(printf '%s\n' "$INSTALL_OUT" | sed -n 's/^PACKAGE=//p' | head -1)"
  record "install apk ($APP_PKG)" "OK"
else
  record "install apk" "FAIL"
  die "APK installation failed - see $RUN_DIR/install.log"
fi

# --- 5/6/7. LAUNCH + TEST + SCREENSHOT --------------------------------------
section "5/8  LAUNCH APPLICATION + RUN AUTOMATED TESTS + CAPTURE SCREENSHOTS"
export BREAD_APP_PACKAGE="${BREAD_APP_PACKAGE:-$APP_PKG}"
if [ "$APP_PKG" != "$TEST_APP_PACKAGE" ]; then
  # A different app was supplied - infer its activity from the APK metadata.
  ACTIVITY="$(sed -n 's/^ACTIVITY=//p' "$INSTALL_OUT" | head -1)"
  [ -n "$ACTIVITY" ] && export BREAD_APP_ACTIVITY="$ACTIVITY"
fi
export BREAD_APP_APK="$APK"

TEST_OUT="$("$SCRIPT_DIR/run-tests.sh" 2>&1 | tee "$RUN_DIR/tests.log")"
TEST_STATUS="${PIPESTATUS[0]}"
if [ "$TEST_STATUS" -eq 0 ]; then
  record "run automated tests" "OK"
else
  record "run automated tests" "FAIL"
fi

# --- 8. COLLECT LOGS + ANALYZE ----------------------------------------------
section "8/8  COLLECT LOGS + ANALYZE"
LOG_OUT="$("$SCRIPT_DIR/collect-logs.sh" --package "$APP_PKG" 2>&1 | tee "$RUN_DIR/logs.log")"
CRASH_VERDICT="$(printf '%s\n' "$LOG_OUT" | sed -n 's/^CRASH_VERDICT=//p' | head -1)"
if [ "$CRASH_VERDICT" = "CLEAN" ]; then
  record "collect logs (no crash)" "OK"
else
  record "collect logs (crash detected: ${CRASH_VERDICT:-UNKNOWN})" "FAIL"
fi

# --- FINAL REPORT ------------------------------------------------------------
PIPELINE_END=$(date +%s)
TOTAL=$((PIPELINE_END - PIPELINE_START))
SUMMARY="$RUN_DIR/summary.txt"

{
  echo "=============================================================="
  echo " BREAD Android Test Pipeline Summary"
  echo "=============================================================="
  echo "run id      : $RUN_ID"
  echo "started     : $(date -Is)"
  echo "total time  : ${TOTAL}s"
  echo "apk         : $APK"
  echo "package     : ${APP_PKG:-unknown}"
  echo "emulator    : $ADB_SERIAL"
  echo "appium      : $APPIUM_URL"
  echo "crash check : ${CRASH_VERDICT:-UNKNOWN}"
  echo
  echo "--- steps ---"
  for r in "${STEP_RESULTS[@]}"; do
    printf '  %-40s %s\n' "${r%%|*}" "${r##*|}"
  done
  echo
  echo "--- artifacts ---"
  echo "  run dir    : $RUN_DIR"
  echo "  screenshots: $SCREENSHOTS_DIR"
  echo "  logs       : $LOGS_DIR"
  echo "  test report: $REPORTS_DIR/test-report.txt"
  echo "  junit xml : $REPORTS_DIR/junit.xml"
} >"$SUMMARY"

section "RESULT"
cat "$SUMMARY"

FAILED=0
for r in "${STEP_RESULTS[@]}"; do
  [ "${r##*|}" = "OK" ] || FAILED=1
done

echo
if [ "$FAILED" -eq 0 ]; then
  ok "PIPELINE PASSED in ${TOTAL}s"
else
  err "PIPELINE FAILED in ${TOTAL}s"
fi
echo
echo "  summary     : $SUMMARY"
echo "  screenshots : $SCREENSHOTS_DIR"
echo "  logs        : $LOGS_DIR"
echo

if [ "$DO_STOP" = "1" ]; then
  "$SCRIPT_DIR/stop-emulator.sh" --all >/dev/null 2>&1 || true
fi

exit "$FAILED"
