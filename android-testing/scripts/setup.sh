#!/usr/bin/env bash
# =============================================================================
# BREAD - Android Emulator Test Harness
# setup.sh - one-shot, idempotent installation of the whole test toolchain.
#
#   scripts/setup.sh              # install everything that is missing
#   scripts/setup.sh --no-apt     # skip apt package installation
#
# What it installs:
#   * /dev/kvm access (hardware acceleration)
#   * Android SDK: cmdline-tools, platform-tools, emulator, platform 34,
#     build-tools 34.0.0, system-images;android-34;default;x86_64
#   * An AVD (bread_test) tuned for a 2-vCPU / 8 GB headless Codespace
#   * Appium 3 + the UiAutomator2 driver
#   * A Python virtualenv with Appium-Python-Client, selenium and pytest
# =============================================================================
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"

SKIP_APT=0
[ "${1:-}" = "--no-apt" ] && SKIP_APT=1

ensure_dirs

CMDLINE_TOOLS_URL="https://dl.google.com/android/repository/commandlinetools-linux-16111833_latest.zip"
CMDLINE_TOOLS_SHA1="e025545c62a8e64c7559119566a569fb1dec5f60"

# -----------------------------------------------------------------------------
section "1/7  Hardware acceleration (/dev/kvm)"
# -----------------------------------------------------------------------------
ensure_kvm_access() {
  if [ ! -e /dev/kvm ]; then
    warn "/dev/kvm does not exist - this host cannot run a hardware-accelerated emulator."
    warn "The AVD will fall back to software rendering (very slow, often unusable)."
    return 1
  fi

  # Opening the device read-write is the only reliable proof that acceleration
  # actually works; a present-but-unusable node is common in containers.
  if python3 - <<'PY' 2>/dev/null
import os, sys
try:
    fd = os.open("/dev/kvm", os.O_RDWR)
    os.close(fd)
    sys.exit(0)
except OSError:
    sys.exit(1)
PY
  then
    ok "/dev/kvm is accessible - hardware acceleration ENABLED"
    return 0
  fi

  warn "/dev/kvm exists but is not accessible to uid $(id -u) - fixing permissions"
  if sudo -n true 2>/dev/null; then
    # ACLs are evaluated at open() time, so they work for already-running
    # processes (a group change would need a new login).
    if sudo apt-get install -y -q acl >/dev/null 2>&1 && \
       sudo setfacl -m u:"$(id -un)":rw /dev/kvm 2>/dev/null; then
      ok "granted ACL access to /dev/kvm"
    elif sudo chmod 0666 /dev/kvm 2>/dev/null; then
      warn "used chmod 0666 fallback on /dev/kvm"
    else
      err "could not grant access to /dev/kvm"
      return 1
    fi
  else
    err "no passwordless sudo - cannot grant /dev/kvm access"
    return 1
  fi

  if python3 - <<'PY' 2>/dev/null
import os, sys
try:
    fd = os.open("/dev/kvm", os.O_RDWR); os.close(fd); sys.exit(0)
except OSError:
    sys.exit(1)
PY
  then
    ok "/dev/kvm is now accessible - hardware acceleration ENABLED"
    return 0
  fi
  err "/dev/kvm still inaccessible"
  return 1
}

KVM_OK=0
ensure_kvm_access && KVM_OK=1

# -----------------------------------------------------------------------------
section "2/7  System libraries for the emulator"
# -----------------------------------------------------------------------------
# The Android emulator is a Qt/QEMU binary. On a headless Ubuntu image it is
# missing a handful of shared libraries (notably libpulse) that break startup.
install_system_libs() {
  if [ "$SKIP_APT" = "1" ]; then
    warn "skipping apt packages (--no-apt)"
    return 0
  fi
  command -v apt-get >/dev/null 2>&1 || { warn "apt-get not available"; return 0; }
  sudo -n true 2>/dev/null || { warn "no passwordless sudo - skipping system libs"; return 0; }

  local pkgs="libpulse0 libnss3 libxcb1 libx11-6 libxcomposite1 libxcursor1 libxi6 \
              libxtst6 libxrandr2 libxdamage1 libxfixes3 libxrender1 libasound2t64 \
              libgl1 libgl1-mesa-dri libdbus-1-3 libxkbcommon0 libxkbfile1 \
              libxshmfence1 libgles2 libvulkan1 acl"
  log "installing system packages: $pkgs"
  if sudo apt-get update -qq >/dev/null 2>&1; then
    sudo apt-get install -y -qq $pkgs >/dev/null 2>&1 \
      && ok "system packages installed" \
      || warn "some system packages failed to install"
  else
    warn "apt-get update failed"
  fi
}

install_system_libs

# -----------------------------------------------------------------------------
section "3/7  Android SDK"
# -----------------------------------------------------------------------------
export ANDROID_HOME ANDROID_SDK_ROOT
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
export JAVA_HOME="$(android_java_home)"

sdkmanager_available() {
  local sdkm; sdkm="$(sdkmanager_bin)"
  [ -x "$sdkm" ] && "$sdkm" --version >/dev/null 2>&1
}

install_cmdline_tools() {
  if sdkmanager_available; then
    ok "command-line tools already installed"
    return 0
  fi
  log "downloading Android SDK command-line tools..."
  local tmp; tmp="$(mktemp -d)"
  if ! curl -fsSL --max-time 900 -o "$tmp/clt.zip" "$CMDLINE_TOOLS_URL"; then
    err "download failed: $CMDLINE_TOOLS_URL"; rm -rf "$tmp"; return 1
  fi
  local actual; actual="$(sha1sum "$tmp/clt.zip" | cut -d' ' -f1)"
  if [ "$actual" != "$CMDLINE_TOOLS_SHA1" ]; then
    err "checksum mismatch (expected $CMDLINE_TOOLS_SHA1, got $actual)"; rm -rf "$tmp"; return 1
  fi
  mkdir -p "$ANDROID_HOME/cmdline-tools"
  unzip -q "$tmp/clt.zip" -d "$tmp/extract"
  rm -rf "$ANDROID_HOME/cmdline-tools/latest"
  mv "$tmp/extract/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
  rm -rf "$tmp"
  ok "command-line tools installed"
}

install_cmdline_tools || die "cannot install Android command-line tools"

SDKM="$(sdkmanager_bin)"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"

log "accepting SDK licenses..."
yes 2>/dev/null | "$SDKM" --sdk_root="$ANDROID_HOME" --licenses >/dev/null 2>&1 || true

log "installing SDK components (this downloads ~2.5 GB on a fresh machine)..."
log "  platform-tools, emulator, $SDK_PLATFORM, $SDK_BUILD_TOOLS, $SDK_SYSTEM_IMAGE"
"$SDKM" --sdk_root="$ANDROID_HOME" --install \
  "platform-tools" "emulator" "$SDK_PLATFORM" "$SDK_BUILD_TOOLS" "$SDK_SYSTEM_IMAGE" \
  2>&1 | grep -v -E '^\s*$' | tail -5

ok "Android SDK ready"
printf '\n%s--- installed SDK packages ---%s\n' "$C_BOLD" "$C_RESET"
"$SDKM" --sdk_root="$ANDROID_HOME" --list_installed 2>/dev/null | sed 's/^/  /'

# -----------------------------------------------------------------------------
section "4/7  AVD: ${AVD_NAME}"
# -----------------------------------------------------------------------------
avdmanager_available() {
  local a; a="$(avdmanager_bin)"
  [ -x "$a" ] && "$a" list avd >/dev/null 2>&1
}

create_avd() {
  local avdpath="$HOME/.android/avd/${AVD_NAME}.avd"
  if [ -d "$avdpath" ]; then
    log "AVD ${AVD_NAME} already exists - recreating for a clean configuration"
    avdmanager_available && avdmanager delete avd -n "$AVD_NAME" >/dev/null 2>&1
    rm -rf "$avdpath" "$HOME/.android/avd/${AVD_NAME}.ini"
  fi
  echo "no" | avdmanager create avd \
    -n "$AVD_NAME" \
    -k "$SDK_SYSTEM_IMAGE" \
    -d "$AVD_DEVICE_PROFILE" \
    --force 2>&1 | tail -3
  [ -d "$avdpath" ] || { err "AVD creation failed"; return 1; }
  ok "AVD ${AVD_NAME} created"
}

create_avd || die "could not create AVD"

# Tune the AVD for a small headless host. These are written into the AVD's
# config.ini so they are reproducible from scratch.
configure_avd() {
  local cfg="$HOME/.android/avd/${AVD_NAME}.avd/config.ini"
  [ -f "$cfg" ] || { err "missing $cfg"; return 1; }

  python3 - "$cfg" "$@" <<'PY'
import sys, re
path = sys.argv[1]
overrides = {
    # --- display: smaller canvas = far less work for the software GPU ---
    "hw.lcd.width": "720",
    "hw.lcd.height": "1280",
    "hw.lcd.density": "320",
    "hw.lcd.depth": "32",
    # --- resources ---
    "hw.ramSize": None,       # filled in by the shell wrapper
    "hw.cpu.ncore": None,
    "disk.dataPartition.size": None,
    "vm.heapSize": "256M",
    # --- headless friendly ---
    "hw.audioInput": "no",
    "hw.audioOutput": "no",
    "hw.camera.back": "none",
    "hw.sdCard": "yes",
    "sdcard.size": "512 MB",
    "showDeviceFrame": "no",
    "hw.keyboard": "yes",      # required for UiAutomator2 text entry
    "hw.gpu.enabled": "yes",
    "hw.gpu.mode": "swiftshader_indirect",
    "hw.mainKeys": "no",
    "hw.gps": "no",
    "hw.sensors.orientation": "no",
    "hw.sensors.proximity": "no",
    "hw.sensors.pressure": "no",
    "hw.sensors.light": "no",
    "hw.sensors.humidity": "no",
    "hw.sensors.magnetic_field": "no",
    "hw.sensors.accelerometer": "no",
    "hw.sensors.gyroscope": "no",
    "hw.sensors.gyroscope_uncalibrated": "no",
    "hw.sensors.humidity": "no",
    "fastboot.forceColdBoot": "no",
    "fastboot.forceFastBoot": "yes",
    "firstboot.bootFromDownloadableSnapshot": "no",
    "runtime.network.speed": "full",
    "runtime.network.latency": "none",
    "test.monitorAdb": "1",
    "avd.name": None,         # filled in by the shell wrapper
    "avd.id": None,
}

extra = {}
for arg in sys.argv[2:]:
    k, _, v = arg.partition("=")
    extra[k] = v
overrides.update({k: v for k, v in extra.items() if v != ""})

with open(path) as f:
    lines = f.read().splitlines()

seen = set()
out = []
# avdmanager writes "key=value" but the emulator rewrites the file on boot as
# "key = value", so tolerate optional whitespace on both sides of '='.
pattern = re.compile(r"^\s*([A-Za-z0-9_.]+)\s*=\s*(.*)$")
for line in lines:
    m = pattern.match(line)
    if m and m.group(1) in overrides:
        key = m.group(1)
        if overrides[key] is None:
            out.append(line)          # keep original value
        else:
            out.append(f"{key}={overrides[key]}")
        seen.add(key)
    else:
        out.append(line)

for key, value in overrides.items():
    if value is not None and key not in seen:
        out.append(f"{key}={value}")

with open(path, "w") as f:
    f.write("\n".join(out) + "\n")
print("config.ini updated")
PY
}

configure_avd "hw.ramSize=${AVD_RAM_MB}M" \
              "hw.cpu.ncore=${AVD_CORES}" \
              "disk.dataPartition.size=${AVD_DISK_MB}M" \
              "avd.name=${AVD_NAME}" \
              "avd.id=${AVD_NAME}" || die "could not configure AVD"

ok "AVD configured: ${AVD_RAM_MB} MB RAM, ${AVD_CORES} cores, ${AVD_RESOLUTION}@${AVD_DENSITY}dpi, ${AVD_DISK_MB} MB data"

# -----------------------------------------------------------------------------
section "5/7  Appium 3 + UiAutomator2 driver"
# -----------------------------------------------------------------------------
if ! command -v appium >/dev/null 2>&1; then
  log "installing Appium 3 via npm..."
  npm install -g appium@3 >/dev/null 2>&1 || { warn "npm install failed"; }
fi
if command -v appium >/dev/null 2>&1; then
  ok "Appium $(appium --version)"
else
  warn "Appium not available"
fi

if ! appium driver list --installed 2>&1 | grep -q "uiautomator2"; then
  log "installing the uiautomator2 driver..."
  appium driver install uiautomator2 >/dev/null 2>&1 || warn "driver install failed"
fi
appium driver list --installed 2>&1 | grep -E "^\- " | sed 's/^/  /'

# -----------------------------------------------------------------------------
section "6/7  Python environment"
# -----------------------------------------------------------------------------
if [ ! -x "$VENV_DIR/bin/python" ]; then
  log "creating virtualenv at $VENV_DIR"
  python3 -m venv "$VENV_DIR" || die "could not create virtualenv"
fi
"$VENV_DIR/bin/pip" install -q --upgrade pip >/dev/null 2>&1 || true
"$VENV_DIR/bin/pip" install -q --upgrade \
  Appium-Python-Client selenium pytest >/dev/null 2>&1 \
  || die "pip install failed"
ok "python deps: $("$VENV_DIR/bin/pip" list 2>/dev/null | grep -i -E '^(Appium-Python-Client|selenium|pytest) ' | tr '\n' ' ' | sed 's/ $//')"

# -----------------------------------------------------------------------------
section "7/7  Shell environment"
# -----------------------------------------------------------------------------
PROFILE_SNIPPET="$HOME/.config/opencode/env.sh"
mkdir -p "$(dirname "$PROFILE_SNIPPET")"
{
  echo "# Added by BREAD android-testing/scripts/setup.sh"
  echo "export ANDROID_HOME=\"$ANDROID_HOME\""
  echo "export ANDROID_SDK_ROOT=\"$ANDROID_HOME\""
  echo "export PATH=\"\$ANDROID_HOME/platform-tools:\$ANDROID_HOME/emulator:\$ANDROID_HOME/cmdline-tools/latest/bin:\$ANDROID_HOME/build-tools/34.0.0:\$PATH\""
  echo "export BREAD_TEST_VENV=\"$VENV_DIR\""
} >"$PROFILE_SNIPPET"
ok "environment written to $PROFILE_SNIPPET"

# -----------------------------------------------------------------------------
section "Summary"
# -----------------------------------------------------------------------------
printf '%s\n' "$C_BOLD"
if [ "$KVM_OK" = "1" ]; then
  echo "  Hardware acceleration : ENABLED (KVM)"
else
  echo "  Hardware acceleration : UNAVAILABLE (software rendering fallback)"
fi
printf '%s\n' "$C_RESET"
env_summary
printf '\n%sNext step:%s scripts/start-emulator.sh\n' "$C_BOLD" "$C_RESET"
