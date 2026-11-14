#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# run-tests.sh - run the Appium/UiAutomator2 UI test suite.
#
#   scripts/run-tests.sh                      # run everything in tests/
#   scripts/run-tests.sh tests/test_smoke.py  # run a single file
#   scripts/run-tests.sh -k "text entry"      # pass extra args to pytest
#   scripts/run-tests.sh --no-appium          # assume Appium is already running
#
# Outputs:
#   reports/junit.xml           JUnit XML (machine readable)
#   reports/test-report.txt     human readable summary
#   reports/screenshots/*.png   screenshots taken during the run
#   reports/logs/appium.log     Appium server log
#
# Exit code is 0 only if every test passed.
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HARNESS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

START_APPIUM=1
PYTEST_ARGS=()
TARGETS=()

while [ $# -gt 0 ]; do
  case "$1" in
    --no-appium) START_APPIUM=0; shift ;;
    -h|--help)
      sed -n '2,20p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) TARGETS+=("$1"); shift ;;
  esac
done

ensure_dirs
export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/platform-tools:$PATH"

# Appium and the Python client need to agree on where the server is.
export APPIUM_SERVER_URL="$APPIUM_URL"
export APPIUM_DEVICE_UDID="$ADB_SERIAL"
export APPIUM_PLATFORM_VERSION="$APPIUM_PLATFORM_VERSION"
export APPIUM_DEVICE_NAME="$APPIUM_DEVICE_NAME"
export BREAD_SCREENSHOTS_DIR="$SCREENSHOTS_DIR"
export BREAD_REPORTS_DIR="$REPORTS_DIR"
export BREAD_APP_PACKAGE="${BREAD_APP_PACKAGE:-$TEST_APP_PACKAGE}"
export BREAD_APP_ACTIVITY="${BREAD_APP_ACTIVITY:-$TEST_APP_ACTIVITY}"

section "Running UI tests"

if ! emulator_running; then
  die "no running emulator. Start it with scripts/start-emulator.sh first."
fi
ok "emulator ready: $ADB_SERIAL"

# Clear logcat so the crash scan that follows only sees THIS run. Without
# this, a crash from an earlier run would be reported again forever.
adb logcat -c >/dev/null 2>&1 || true
log "logcat buffer cleared (crash scan will only cover this run)"

if [ "$START_APPIUM" = "1" ]; then
  appium_start || die "could not start Appium"
fi
if ! appium_running; then
  die "Appium is not reachable at $APPIUM_URL"
fi

PY="$(py_bin)"
[ -x "$PY" ] || PY="python3"
if ! "$PY" -c "import pytest" >/dev/null 2>&1; then
  die "pytest is not installed in $VENV_DIR - run scripts/setup.sh"
fi

# --- test selection ---------------------------------------------------------
if [ ${#TARGETS[@]} -gt 0 ]; then
  TEST_PATHS=()
  for t in "${TARGETS[@]}"; do
    if [ -e "$t" ]; then TEST_PATHS+=("$t"); else die "no such test path: $t"; fi
  done
else
  TEST_PATHS=("$HARNESS_DIR/tests")
fi

JUNIT="$REPORTS_DIR/junit.xml"
REPORT="$REPORTS_DIR/test-report.txt"
rm -f "$JUNIT"

log "pytest ${TEST_PATHS[*]}"
START_TS=$(date +%s)

set +e
"$PY" -m pytest \
  "${TEST_PATHS[@]}" \
  -v \
  --junitxml="$JUNIT" \
  --tb=short \
  -p no:cacheprovider \
  2>&1 | tee "$REPORTS_DIR/pytest-stdout.txt"
PYTEST_STATUS=${PIPESTATUS[0]}
set -e

END_TS=$(date +%s)
DURATION=$((END_TS - START_TS))

# --- report -----------------------------------------------------------------
{
  echo "=============================================================="
  echo " BREAD Android UI Test Report"
  echo "=============================================================="
  echo "finished   : $(date -Is)"
  echo "duration   : ${DURATION}s"
  echo "emulator   : $ADB_SERIAL"
  echo "appium     : $APPIUM_URL"
  echo "app        : ${BREAD_APP_PACKAGE}/${BREAD_APP_ACTIVITY}"
  echo "exit code  : $PYTEST_STATUS"
  echo
  if [ "$PYTEST_STATUS" -eq 0 ]; then
    echo "RESULT     : PASS"
  else
    echo "RESULT     : FAIL"
  fi
  echo
  echo "--- pytest output ---"
  cat "$REPORTS_DIR/pytest-stdout.txt"
  echo
  echo "--- artifacts ---"
  ls -1 "$SCREENSHOTS_DIR" 2>/dev/null | sed 's/^/  screenshot: /'
  echo "  junit: $JUNIT"
  echo "  logs : $LOGS_DIR"
} >"$REPORT"

section "Test result"
if [ "$PYTEST_STATUS" -eq 0 ]; then
  ok "PASS  (${DURATION}s)  report: $REPORT"
else
  err "FAIL  (${DURATION}s)  report: $REPORT"
fi

printf 'RESULT=%s\n' "$([ "$PYTEST_STATUS" -eq 0 ] && echo PASS || echo FAIL)"
printf 'DURATION_SECONDS=%s\n' "$DURATION"
printf 'REPORT=%s\n' "$REPORT"
printf 'JUNIT=%s\n' "$JUNIT"

exit "$PYTEST_STATUS"
