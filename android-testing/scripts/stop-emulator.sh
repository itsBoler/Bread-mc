#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# stop-emulator.sh - shut the headless AVD down cleanly.
#
#   scripts/stop-emulator.sh          # graceful shutdown
#   scripts/stop-emulator.sh --force  # SIGKILL the emulator process
#   scripts/stop-emulator.sh --all    # also stop the Appium server
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

FORCE=0
STOP_APPIUM=0
for arg in "$@"; do
  case "$arg" in
    --force) FORCE=1 ;;
    --all)   STOP_APPIUM=1 ;;
    -h|--help)
      sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) die "unknown option: $arg" ;;
  esac
done

export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/platform-tools:$PATH"

section "Stopping emulator ${AVD_NAME}"

if ! emulator_running && ! pgrep -f "qemu-system-x86_64.*${AVD_NAME}" >/dev/null 2>&1; then
  ok "emulator is not running"
else
  if [ "$FORCE" = "1" ]; then
    warn "force killing emulator processes"
    pkill -9 -f "qemu-system-x86_64.*${AVD_NAME}" 2>/dev/null || true
  else
    log "sending graceful shutdown via adb emu kill"
    adb emu kill >/dev/null 2>&1 || true
    waited=0
    while [ "$waited" -lt 30 ] && pgrep -f "qemu-system-x86_64.*${AVD_NAME}" >/dev/null 2>&1; do
      sleep 1; waited=$((waited + 1))
    done
    if pgrep -f "qemu-system-x86_64.*${AVD_NAME}" >/dev/null 2>&1; then
      warn "graceful shutdown timed out - killing"
      pkill -9 -f "qemu-system-x86_64.*${AVD_NAME}" 2>/dev/null || true
    fi
  fi
  ok "emulator stopped"
fi

rm -f "$STATE_DIR/emulator.pid"

# Let adb clean up the transport entry.
adb kill-server >/dev/null 2>&1 || true

if [ "$STOP_APPIUM" = "1" ]; then
  appium_stop
fi

ok "done"
