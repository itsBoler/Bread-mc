#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# Shared helper library. Source this, do not execute it.
#
#   source "$(dirname "$0")/lib.sh"
# =============================================================================

# Guard against double-sourcing.
if [ -n "${BREAD_HARNESS_LIB_LOADED:-}" ]; then
  return 0
fi
BREAD_HARNESS_LIB_LOADED=1

# --- Paths ------------------------------------------------------------------
LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HARNESS_DIR="$(cd "$LIB_DIR/.." && pwd)"
CONFIG_FILE="${BREAD_CONFIG:-$HARNESS_DIR/config/emulator.env}"

if [ ! -f "$CONFIG_FILE" ]; then
  echo "ERROR: config not found: $CONFIG_FILE" >&2
  exit 1
fi
# shellcheck disable=SC1090
source "$CONFIG_FILE"

# --- Logging ----------------------------------------------------------------
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
  C_RESET=$'\033[0m'; C_INFO=$'\033[36m'; C_OK=$'\033[32m'
  C_WARN=$'\033[33m'; C_ERR=$'\033[31m'; C_BOLD=$'\033[1m'
else
  C_RESET=''; C_INFO=''; C_OK=''; C_WARN=''; C_ERR=''; C_BOLD=''
fi

_ts() { date +'%H:%M:%S'; }
log()     { printf '%s %s[ .. ]%s %s\n' "$(_ts)" "$C_INFO"  "$C_RESET" "$*"; }
ok()      { printf '%s %s[ ok ]%s %s\n' "$(_ts)" "$C_OK"    "$C_RESET" "$*"; }
warn()    { printf '%s %s[warn]%s %s\n' "$(_ts)" "$C_WARN"  "$C_RESET" "$*" >&2; }
err()     { printf '%s %s[fail]%s %s\n' "$(_ts)" "$C_ERR"   "$C_RESET" "$*" >&2; }
die()     { err "$*"; exit 1; }
section() { printf '\n%s%s== %s ==%s\n' "$C_BOLD" "$C_INFO" "$*" "$C_RESET"; }

# --- Tool resolution --------------------------------------------------------
# All of these are looked up in the SDK rather than assumed to be on PATH.
sdk_path() {
  printf '%s/%s' "$ANDROID_HOME" "$1"
}

adb_bin() {
  local p; p="$(sdk_path platform-tools/adb)"
  [ -x "$p" ] && printf '%s' "$p" || command -v adb
}

emulator_bin() {
  local p; p="$(sdk_path emulator/emulator)"
  [ -x "$p" ] && printf '%s' "$p" || command -v emulator
}

avdmanager_bin() {
  local p; p="$(sdk_path cmdline-tools/latest/bin/avdmanager)"
  [ -x "$p" ] && printf '%s' "$p" || command -v avdmanager
}

sdkmanager_bin() {
  local p; p="$(sdk_path cmdline-tools/latest/bin/sdkmanager)"
  [ -x "$p" ] && printf '%s' "$p" || command -v sdkmanager
}

build_tools_dir() {
  local d; d="$(sdk_path build-tools/34.0.0)"
  [ -d "$d" ] && printf '%s' "$d" || printf '%s' "$(ls -d "$(sdk_path build-tools)"/*/ 2>/dev/null | tail -1)"
}

# Android build tools require JDK 17/21. The Codespaces default JDK 25 is too
# new for some AGP/d8 combinations, so prefer a JDK 21 when one is installed.
android_java_home() {
  if [ -n "${JAVA_HOME_FOR_ANDROID:-}" ] && [ -d "$JAVA_HOME_FOR_ANDROID" ]; then
    printf '%s' "$JAVA_HOME_FOR_ANDROID"; return
  fi
  local candidate
  for candidate in \
    "$HOME/.sdkman/candidates/java/21" \
    "/usr/local/sdkman/candidates/java/21" \
    "$HOME/.sdkman/candidates/java/17" \
    "/usr/local/sdkman/candidates/java/17"; do
    if [ -x "$candidate/bin/javac" ]; then
      printf '%s' "$candidate"; return
    fi
  done
  # Fall back to any JDK <= 21 found under sdkman.
  local j
  for j in /usr/local/sdkman/candidates/java/*/ "$HOME"/.sdkman/candidates/java/*/; do
    [ -x "$j/bin/javac" ] || continue
    local ver; ver="$("$j/bin/javac" -version 2>&1 | sed -n 's/^javac \([0-9]*\).*/\1/p')"
    case "$ver" in
      17|18|19|20|21) printf '%s' "${j%/}"; return ;;
    esac
  done
  printf '%s' "${JAVA_HOME:-}"
}

# --- Emulator / device helpers ----------------------------------------------
adb() {
  local a; a="$(adb_bin)"
  [ -n "$a" ] || die "adb not found. Run scripts/setup.sh first."
  "$a" -s "$ADB_SERIAL" "$@"
}

# Wait until adb reports the device as present.
wait_for_device() {
  local timeout="${1:-120}" waited=0
  while [ "$waited" -lt "$timeout" ]; do
    if adb get-state >/dev/null 2>&1; then
      return 0
    fi
    sleep 2; waited=$((waited + 2))
  done
  return 1
}

# Wait until sys.boot_completed == 1 AND package manager is responsive.
wait_for_boot() {
  local timeout="${1:-$BOOT_TIMEOUT_SECONDS}" waited=0
  log "waiting for Android boot (timeout ${timeout}s)..."
  while [ "$waited" -lt "$timeout" ]; do
    if adb get-state >/dev/null 2>&1; then
      local boot pm
      boot="$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')"
      pm="$(adb shell pm path android 2>/dev/null | tr -d '\r')"
      if [ "$boot" = "1" ] && [ -n "$pm" ]; then
        ok "boot completed"
        return 0
      fi
    fi
    sleep 3; waited=$((waited + 3))
    if [ $((waited % 30)) -eq 0 ]; then
      log "  still booting... ${waited}s elapsed"
    fi
  done
  return 1
}

emulator_running() {
  adb get-state >/dev/null 2>&1
}

# Disable animations and background noise so UI tests are deterministic.
tune_device() {
  log "tuning device (animations off, stay-awake, window scaling)..."
  adb shell settings put global window_animation_scale 0 >/dev/null 2>&1 || true
  adb shell settings put global transition_animation_scale 0 >/dev/null 2>&1 || true
  adb shell settings put global animator_duration_scale 0 >/dev/null 2>&1 || true
  adb shell settings put global development_settings_enabled 1 >/dev/null 2>&1 || true
  adb shell svc power stayon true >/dev/null 2>&1 || true
  adb shell settings put global sysui_demo_allowed 0 >/dev/null 2>&1 || true
  # Keep the screen on for headless UI tests.
  adb shell input keyevent KEYCODE_WAKEUP >/dev/null 2>&1 || true
  adb shell wm dismiss-keyguard >/dev/null 2>&1 || true
  ok "device tuned"
}

# --- Appium helpers ---------------------------------------------------------
appium_running() {
  curl -fsS --max-time 3 "${APPIUM_URL}/status" >/dev/null 2>&1
}

appium_start() {
  if appium_running; then
    ok "Appium already running at ${APPIUM_URL}"
    return 0
  fi
  command -v appium >/dev/null 2>&1 || die "appium not found. Run scripts/setup.sh first."
  mkdir -p "$LOGS_DIR"
  log "starting Appium on ${APPIUM_HOST}:${APPIUM_PORT} (log: ${APPIUM_LOG})"
  nohup appium --address "$APPIUM_HOST" --port "$APPIUM_PORT" \
    --log-level info --log-timestamp \
    >"$APPIUM_LOG" 2>&1 &
  echo $! >"$STATE_DIR/appium.pid"
  local waited=0
  while [ "$waited" -lt 60 ]; do
    if appium_running; then
      ok "Appium ready at ${APPIUM_URL}"
      return 0
    fi
    sleep 1; waited=$((waited + 1))
  done
  err "Appium did not become ready; see $APPIUM_LOG"
  tail -20 "$APPIUM_LOG" >&2 || true
  return 1
}

appium_stop() {
  if [ -f "$STATE_DIR/appium.pid" ]; then
    local pid; pid="$(cat "$STATE_DIR/appium.pid")"
    if kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      ok "stopped Appium (pid $pid)"
    fi
    rm -f "$STATE_DIR/appium.pid"
  fi
}

# --- Python helpers ---------------------------------------------------------
py_bin() {
  if [ -x "$VENV_DIR/bin/python" ]; then
    printf '%s' "$VENV_DIR/bin/python"
  else
    command -v python3
  fi
}

# --- Misc -------------------------------------------------------------------
ensure_dirs() {
  mkdir -p "$REPORTS_DIR" "$LOGS_DIR" "$SCREENSHOTS_DIR" "$STATE_DIR"
}

# Print a compact machine-readable summary of the environment (used by the
# final report and by agents that need to re-orient themselves).
env_summary() {
  cat <<EOF
opencode_harness:    BREAD android-testing
android_home:        $ANDROID_HOME
avd_name:            $AVD_NAME
avd_api:             $AVD_API_LEVEL
avd_abi:             $AVD_ABI
avd_ram_mb:          $AVD_RAM_MB
avd_cores:           $AVD_CORES
avd_resolution:      $AVD_RESOLUTION @ ${AVD_DENSITY}dpi
emulator_serial:     $ADB_SERIAL
emulator_port:       $EMULATOR_PORT
emulator_gpu:        $EMULATOR_GPU
appium_url:          $APPIUM_URL
reports_dir:         $REPORTS_DIR
EOF
}
