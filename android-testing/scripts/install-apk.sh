#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# install-apk.sh - install (or reinstall) an APK on the running emulator.
#
#   scripts/install-apk.sh app/build/app.apk
#   scripts/install-apk.sh app.apk --uninstall-first
#   scripts/install-apk.sh app.apk --print-activity
#
# On success the detected package name and launchable activity are printed as
# KEY=VALUE lines so other scripts can consume them.
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

APK=""
UNINSTALL_FIRST=0
PRINT_ACTIVITY=0

while [ $# -gt 0 ]; do
  case "$1" in
    --uninstall-first) UNINSTALL_FIRST=1; shift ;;
    --print-activity)  PRINT_ACTIVITY=1; shift ;;
    -h|--help)
      sed -n '2,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    -*) die "unknown option: $1" ;;
    *)  [ -z "$APK" ] && { APK="$1"; shift; } || die "unexpected argument: $1" ;;
  esac
done

[ -n "$APK" ] || die "usage: install-apk.sh <path-to.apk> [--uninstall-first] [--print-activity]"
[ -f "$APK" ] || die "APK not found: $APK"
APK="$(cd "$(dirname "$APK")" && pwd)/$(basename "$APK")"

export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/platform-tools:$PATH"

emulator_running || die "no running emulator. Start it with scripts/start-emulator.sh first."

# -----------------------------------------------------------------------------
section "Installing $(basename "$APK")"
# -----------------------------------------------------------------------------

# Read the package name and the launchable activity straight out of the APK.
detect_app_info() {
  local bt; bt="$(build_tools_dir)"
  local aapt2="$bt/aapt2"
  [ -x "$aapt2" ] || aapt2="$bt/aapt"
  [ -x "$aapt2" ] || return 1
  local out
  out="$("$aapt2" dump badging "$APK" 2>/dev/null)" || return 1
  PKG="$(printf '%s\n' "$out" | sed -n "s/^package: name='\([^']*\)'.*/\1/p" | head -1)"
  ACTIVITY="$(printf '%s\n' "$out" | sed -n "s/^launchable-activity: name='\([^']*\)'.*/\1/p" | head -1)"
  [ -n "$PKG" ] || return 1
  [ -n "$ACTIVITY" ] || return 1
  return 0
}

PKG=""
ACTIVITY=""
if ! detect_app_info; then
  warn "could not read package metadata from the APK (aapt2 unavailable?)"
fi

if [ -n "$PKG" ] && [ "$UNINSTALL_FIRST" = "1" ]; then
  log "uninstalling existing $PKG"
  adb uninstall "$PKG" >/dev/null 2>&1 || true
fi

log "adb install -r -g -t"
install_once() {
  adb install -r -g -t "$APK" >"$STATE_DIR/last-install.log" 2>&1
}

install_once
INSTALL_RC=$?
cat "$STATE_DIR/last-install.log"

# A rebuilt APK signed with a different key cannot be installed over an
# existing one. Recover automatically: uninstall, then install again.
if grep -q "INSTALL_FAILED_UPDATE_INCOMPATIBLE\|INSTALL_FAILED_VERSION_DOWNGRADE" \
     "$STATE_DIR/last-install.log" && [ -n "$PKG" ]; then
  warn "signature/version conflict - uninstalling $PKG and retrying"
  adb uninstall "$PKG" >/dev/null 2>&1 || true
  install_once
  INSTALL_RC=$?
  cat "$STATE_DIR/last-install.log"
fi

if [ "$INSTALL_RC" -ne 0 ] || grep -qiE "failure \[|^adb: failed to install" "$STATE_DIR/last-install.log"; then
  err "adb install failed"
  exit 1
fi
ok "installed"

if [ -z "$PKG" ]; then
  warn "package name unknown - pass it explicitly if you need it"
  exit 0
fi

# Confirm the package really landed.
if adb shell pm path "$PKG" 2>/dev/null | grep -q "package:"; then
  ok "package present: $PKG"
else
  err "package $PKG not found after install"
  exit 1
fi

printf 'PACKAGE=%s\n' "$PKG"
[ -n "$ACTIVITY" ] && printf 'ACTIVITY=%s\n' "$ACTIVITY"

if [ "$PRINT_ACTIVITY" = "1" ] && [ -n "$ACTIVITY" ]; then
  printf '%s\n' "$ACTIVITY"
fi
