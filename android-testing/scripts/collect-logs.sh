#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# collect-logs.sh - dump logcat, detect crashes/ANRs, and archive artefacts.
#
#   scripts/collect-logs.sh                     # collect into reports/logs/
#   scripts/collect-logs.sh --package com.foo   # also scan one package
#   scripts/collect-logs.sh --since-boot        # only since the last boot
#
# Produces:
#   reports/logs/logcat-full.txt   every log line
#   reports/logs/logcat-crash.txt  FATAL EXCEPTION / tombstone / ANR lines
#   reports/logs/crash-summary.txt verdict
#   reports/logs/dumpsys.txt       activity/service state
#   reports/screenshots/*.png      screen grabs
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

PACKAGE=""
SINCE_BOOT=0
while [ $# -gt 0 ]; do
  case "$1" in
    --package)   PACKAGE="${2:-}"; shift 2 ;;
    --since-boot) SINCE_BOOT=1; shift ;;
    -h|--help)
      sed -n '2,18p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done

ensure_dirs
export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/platform-tools:$PATH"

STAMP="$(date +%Y%m%d-%H%M%S)"
LOG_DIR="$LOGS_DIR"
mkdir -p "$LOG_DIR" "$SCREENSHOTS_DIR"

emulator_running || die "no running emulator - nothing to collect."

section "Collecting logs"

# --- logcat -----------------------------------------------------------------
FULL="$LOG_DIR/logcat-full.txt"
CRASH="$LOG_DIR/logcat-crash.txt"

if [ "$SINCE_BOOT" = "1" ]; then
  log "dumping logcat (since boot)"
  adb logcat -d -v threadtime -b all -T 1 >"$FULL" 2>/dev/null || adb logcat -d -v threadtime >"$FULL" 2>/dev/null || true
else
  log "dumping logcat (all buffers)"
  adb logcat -d -v threadtime -b all >"$FULL" 2>/dev/null || adb logcat -d -v threadtime >"$FULL" 2>/dev/null || true
fi

if [ ! -s "$FULL" ]; then
  warn "logcat produced no output"
  : >"$FULL"
fi
ok "logcat -> $FULL ($(wc -l <"$FULL") lines)"

# --- crash detection --------------------------------------------------------
# Crash signatures are split into two classes:
#
#   * ALWAYS a crash, whoever owns the process:
#       FATAL EXCEPTION        - uncaught Java exception
#       Fatal signal / backtrace - native crash (SIGSEGV, SIGABRT, ...)
#   * Only a crash when it names the package under test:
#       am_crash / am_anr      - ActivityManager's own crash/ANR record
#
# Patterns like "Process X has died" are deliberately NOT used: Android kills
# and restarts system and app processes routinely (WebViewLoader, locale
# trackers, Appium's own relaunch) and that is not a crash.
GENERIC_PATTERNS='FATAL EXCEPTION|Fatal signal|Fatal backtrace|\*\*\* \*\*\*\* \*\*\*\*'

scan_crashes() {
  : >"$CRASH"
  {
    grep -aE "$GENERIC_PATTERNS" "$FULL" 2>/dev/null
    if [ -n "$PACKAGE" ]; then
      grep -aE "am_crash:.*${PACKAGE}|am_anr:.*${PACKAGE}|ANR in ${PACKAGE}" "$FULL" 2>/dev/null
    else
      grep -aE "am_crash:|am_anr:|ANR in " "$FULL" 2>/dev/null
    fi
  } | grep -av '^$' | sort -u >"$CRASH"
}

scan_crashes

SUMMARY="$LOG_DIR/crash-summary.txt"
APP_PID=""
[ -n "$PACKAGE" ] && APP_PID="$(adb shell pidof "$PACKAGE" 2>/dev/null | tr -d '\r')"

{
  echo "Crash scan - $STAMP"
  echo "package filter: ${PACKAGE:-<all packages>}"
  echo
  echo "logcat lines:   $(wc -l <"$FULL")"
  echo "crash markers:  $(wc -l <"$CRASH")"
  if [ -n "$PACKAGE" ]; then
    if [ -n "$APP_PID" ]; then
      echo "app process:    RUNNING (pid $APP_PID)"
    else
      echo "app process:    NOT RUNNING"
    fi
  fi
  echo
  if [ -s "$CRASH" ]; then
    echo "--- crash markers ---"
    cat "$CRASH"
    echo
    echo "--- surrounding context ---"
    grep -aE -B3 -A12 "$GENERIC_PATTERNS" "$FULL" | head -120
  else
    echo "No crash signatures found."
  fi
} >"$SUMMARY"

if [ -s "$CRASH" ]; then
  warn "crash signatures detected -> $CRASH"
  CRASH_VERDICT="CRASH_DETECTED"
elif [ -n "$PACKAGE" ] && [ -z "$APP_PID" ]; then
  # No crash was logged. The app is simply not running any more, which is
  # normal: Appium stops the application when the test session ends.
  ok "no crash signatures detected (app stopped after the session - expected)"
  CRASH_VERDICT="CLEAN"
  APP_STATE="STOPPED"
else
  ok "no crash signatures detected"
  CRASH_VERDICT="CLEAN"
  APP_STATE="RUNNING"
fi
[ -n "${APP_STATE:-}" ] || APP_STATE="RUNNING"

# --- dumpsys ----------------------------------------------------------------
log "collecting dumpsys activity + meminfo"
{
  echo "===== activity processes ====="
  adb shell dumpsys activity processes 2>/dev/null | grep -aE "ProcessRecord|packageList|ANR" | head -60
  echo
  echo "===== meminfo ====="
  adb shell dumpsys meminfo 2>/dev/null | head -40
} >"$LOG_DIR/dumpsys.txt"
ok "dumpsys -> $LOG_DIR/dumpsys.txt"

# --- screenshots ------------------------------------------------------------
SHOT="$SCREENSHOTS_DIR/screen-$STAMP.png"
if adb exec-out screencap -p >"$SHOT" 2>/dev/null && [ -s "$SHOT" ]; then
  ok "screenshot -> $SHOT ($(stat -c%s "$SHOT") bytes)"
else
  rm -f "$SHOT"
  warn "screencap failed"
fi

# --- summary ----------------------------------------------------------------
{
  echo "timestamp: $STAMP"
  echo "serial:    $ADB_SERIAL"
  echo "verdict:   $CRASH_VERDICT"
  echo "logs:      $LOG_DIR"
} >"$LOG_DIR/collection-summary.txt"

printf '\nPACKAGE=%s\n' "${PACKAGE:-none}"
printf 'CRASH_VERDICT=%s\n' "$CRASH_VERDICT"
printf 'APP_STATE=%s\n' "$APP_STATE"
printf 'LOGCAT=%s\n' "$FULL"
printf 'CRASH_LOG=%s\n' "$CRASH"
printf 'SUMMARY=%s\n' "$SUMMARY"
