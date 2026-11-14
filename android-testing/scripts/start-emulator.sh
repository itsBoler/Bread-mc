#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# start-emulator.sh - boot the headless AVD and wait until Android is usable.
#
#   scripts/start-emulator.sh              # boot (or reuse a running emulator)
#   scripts/start-emulator.sh --wipe-data  # start from a clean userdata partition
#   scripts/start-emulator.sh --cold       # ignore any saved snapshot
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

WIPE_DATA=0
COLD_BOOT=0
for arg in "$@"; do
  case "$arg" in
    --wipe-data) WIPE_DATA=1 ;;
    --cold)      COLD_BOOT=1 ;;
    -h|--help)
      sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) die "unknown option: $arg" ;;
  esac
done

ensure_dirs
EMULATOR="$(emulator_bin)"
[ -x "$EMULATOR" ] || die "emulator not found at $EMULATOR - run scripts/setup.sh first"

export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"

# -----------------------------------------------------------------------------
section "Starting emulator ${AVD_NAME}"
# -----------------------------------------------------------------------------

# --- Acceleration detection -------------------------------------------------
# Never assume /dev/kvm being present means acceleration works: prove it by
# actually opening the device read-write.
ACCEL_MODE="off"
if python3 - <<'PY' 2>/dev/null
import os, sys
try:
    fd = os.open("/dev/kvm", os.O_RDWR); os.close(fd); sys.exit(0)
except OSError:
    sys.exit(1)
PY
then
  ACCEL_MODE="kvm"
  ok "KVM accessible -> hardware acceleration ENABLED"
else
  warn "/dev/kvm unusable -> falling back to software emulation (very slow)"
  # Try to repair it the same way setup.sh does.
  if sudo -n true 2>/dev/null; then
    sudo apt-get install -y -qq acl >/dev/null 2>&1 || true
    sudo setfacl -m u:"$(id -un)":rw /dev/kvm 2>/dev/null || sudo chmod 0666 /dev/kvm 2>/dev/null || true
    if python3 - <<'PY' 2>/dev/null
import os, sys
try:
    fd = os.open("/dev/kvm", os.O_RDWR); os.close(fd); sys.exit(0)
except OSError:
    sys.exit(1)
PY
    then
      ACCEL_MODE="kvm"
      ok "repaired /dev/kvm permissions -> hardware acceleration ENABLED"
    fi
  fi
fi

# --- Already running? -------------------------------------------------------
if emulator_running; then
  ok "emulator already running and responsive ($ADB_SERIAL)"
  if [ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = "1" ]; then
    ok "Android is booted"
    tune_device
    exit 0
  fi
  warn "device present but not booted yet - waiting..."
  wait_for_boot || die "emulator did not finish booting"
  tune_device
  exit 0
fi

# Stale process holding the port?
if pgrep -f "qemu-system-x86_64.*${AVD_NAME}" >/dev/null 2>&1; then
  warn "found a stale emulator process for ${AVD_NAME} - killing it"
  pkill -f "qemu-system-x86_64.*${AVD_NAME}" 2>/dev/null || true
  sleep 3
fi

# --- Build the command line -------------------------------------------------
GPU_FLAG=(-gpu "$EMULATOR_GPU")
if [ "$EMULATOR_GPU" = "auto" ]; then
  GPU_FLAG=(-gpu auto)
fi

ACCEL_FLAG=(-accel off)
if [ "$ACCEL_MODE" = "kvm" ]; then
  ACCEL_FLAG=(-accel on)
fi

SNAPSHOT_FLAG=()
if [ "$EMULATOR_USE_SNAPSHOT" = "no" ] || [ "$COLD_BOOT" = "1" ]; then
  SNAPSHOT_FLAG=(-no-snapshot-load -no-snapshot-save)
else
  SNAPSHOT_FLAG=(-no-snapshot-save)
fi

WIPE_FLAG=()
[ "$WIPE_DATA" = "1" ] && WIPE_FLAG=(-wipe-data)

EMU_ARGS=(
  -avd "$AVD_NAME"
  -port "$EMULATOR_PORT"
  -memory "$AVD_RAM_MB"
  -cores "$AVD_CORES"
  -partition-size "$AVD_DISK_MB"
  -no-window                 # headless: no X display needed
  -no-audio                  # no sound device in the container
  -no-boot-anim              # faster boot
  -no-snapshot-save
  "${GPU_FLAG[@]}"
  "${ACCEL_FLAG[@]}"
  "${SNAPSHOT_FLAG[@]}"
  "${WIPE_FLAG[@]}"
  -netdelay none
  -netspeed full
)

log "emulator args: ${EMU_ARGS[*]}"

# --- Launch -----------------------------------------------------------------
: >"$EMULATOR_LOG"
BOOT_START=$(date +%s)
nohup "$EMULATOR" "${EMU_ARGS[@]}" >>"$EMULATOR_LOG" 2>&1 &
EMU_PID=$!
echo "$EMU_PID" >"$STATE_DIR/emulator.pid"
log "emulator started (pid $EMU_PID), log: $EMULATOR_LOG"

# --- Wait for boot ----------------------------------------------------------
if ! wait_for_device 180; then
  err "emulator did not appear on adb within 180s"
  tail -40 "$EMULATOR_LOG" >&2
  exit 1
fi
ok "adb sees $ADB_SERIAL"

if ! wait_for_boot "$BOOT_TIMEOUT_SECONDS"; then
  err "Android did not finish booting within ${BOOT_TIMEOUT_SECONDS}s"
  tail -40 "$EMULATOR_LOG" >&2
  exit 1
fi

tune_device

# --- Report actual runtime configuration ------------------------------------
section "Emulator status"
BOOT_SECONDS=$(( $(date +%s) - ${BOOT_START:-$(date +%s)} ))
ACCEL_REPORT="$("$EMULATOR" -accel-check 2>&1 | tr '\n' ' ')"
printf '  serial      : %s\n' "$ADB_SERIAL"
printf '  accel-check : %s\n' "$ACCEL_REPORT"
printf '  gpu         : %s\n' "$EMULATOR_GPU"
printf '  ram (host)  : %s MB requested\n' "$AVD_RAM_MB"
printf '  ram (guest) : %s MB\n' "$(adb shell cat /proc/meminfo 2>/dev/null | sed -n 's/^MemTotal:[[:space:]]*\([0-9]*\) kB.*/\1/p' | awk '{printf "%d", $1/1024}')"
printf '  cores       : %s\n' "$AVD_CORES"
printf '  android     : %s (API %s)\n' "$(adb shell getprop ro.build.version.release 2>/dev/null | tr -d '\r')" "$(adb shell getprop ro.build.version.sdk 2>/dev/null | tr -d '\r')"
printf '  model       : %s\n' "$(adb shell getprop ro.product.model 2>/dev/null | tr -d '\r')"
printf '  boot time   : %ss\n' "$BOOT_SECONDS"
ok "emulator is ready"
