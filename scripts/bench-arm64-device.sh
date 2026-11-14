#!/usr/bin/env bash
# =============================================================================
# BREAD — physical ARM64 device benchmark harness.
#
# Records device/GPU/backend metadata, CPU-side frame pacing, initial mesh
# timing, draw counts and memory for one benchmark APK. It does NOT claim GPU
# execution time: BREAD currently exposes no GPU timestamps. Use Perfetto or
# Android GPU Inspector on the device to collect GPU time separately.
#
# Refuses to run on non-arm64 devices and never substitutes emulator numbers.
#
# Usage:
#   scripts/bench-arm64-device.sh --apk out/bench-reference-arm64-debug.apk \
#       [--seconds 30] [--serial <adb-serial>] [--out out/benchmarks]
# =============================================================================
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

APK=""; SECS=30; SERIAL="${ANDROID_SERIAL:-}"; OUTDIR="out/benchmarks"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --apk) APK="$2"; shift 2 ;;
    --seconds) SECS="$2"; shift 2 ;;
    --serial) SERIAL="$2"; shift 2 ;;
    --out) OUTDIR="$2"; shift 2 ;;
    -h|--help) sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
[ -n "$APK" ] || { echo "usage: $0 --apk <arm64 apk> [--seconds N]" >&2; exit 2; }
[ -f "$APK" ] || { echo "missing APK: $APK" >&2; exit 2; }
mkdir -p "$OUTDIR"
ADB="${ADB:-${ANDROID_HOME:-$HOME/android-sdk}/platform-tools/adb}"
command -v "$ADB" >/dev/null || { echo "adb not found" >&2; exit 2; }

if [ -z "$SERIAL" ]; then
  SERIAL="$("$ADB" devices | awk 'NR>1 && $2=="device" {print $1; exit}')"
fi
[ -n "$SERIAL" ] || { echo "no adb device; physical ARM64 hardware required" >&2; exit 2; }

ABI="$("$ADB" -s "$SERIAL" shell getprop ro.product.cpu.abi | tr -d '\r')"
case "$ABI" in
  arm64*) ;;
  *) echo "device $SERIAL is '$ABI', not arm64; refusing to benchmark" >&2; exit 2 ;;
esac

prop() { "$ADB" -s "$SERIAL" shell getprop "$1" | tr -d '\r'; }
MODEL="$(prop ro.product.model)"
MANUFACTURER="$(prop ro.product.manufacturer)"
DEVICE="$(prop ro.product.device)"
SOC="$(prop ro.soc.model)"
SOC_VENDOR="$(prop ro.soc.manufacturer)"
ANDROID="$(prop ro.build.version.release)"
SDK="$(prop ro.build.version.sdk)"
FINGERPRINT="$(prop ro.build.fingerprint)"
EGL="$(prop ro.hardware.egl)"
RESOLUTION="$("$ADB" -s "$SERIAL" shell wm size | tr -d '\r' | tr '\n' ' ')"
DENSITY="$("$ADB" -s "$SERIAL" shell wm density | tr -d '\r' | tr '\n' ' ')"

"$ADB" -s "$SERIAL" install -r "$APK" >/dev/null
"$ADB" -s "$SERIAL" shell settings put system screen_off_timeout 1800000 >/dev/null 2>&1 || true
"$ADB" -s "$SERIAL" shell svc power stayon true >/dev/null 2>&1 || true
"$ADB" -s "$SERIAL" shell input keyevent KEYCODE_WAKEUP >/dev/null 2>&1 || true
"$ADB" -s "$SERIAL" shell am force-stop com.bread.engine >/dev/null 2>&1 || true
"$ADB" -s "$SERIAL" logcat -c
"$ADB" -s "$SERIAL" shell am start -n com.bread.engine/android.app.NativeActivity >/dev/null
sleep 12
"$ADB" -s "$SERIAL" logcat -d -v threadtime > "$OUTDIR/.startup-log.txt" 2>/dev/null || true
# Collect only the steady-state window.
"$ADB" -s "$SERIAL" logcat -c
sleep "$SECS"
"$ADB" -s "$SERIAL" logcat -d -v threadtime > "$OUTDIR/.frame-log.txt" 2>/dev/null || true
"$ADB" -s "$SERIAL" shell dumpsys meminfo com.bread.engine > "$OUTDIR/.meminfo.txt" 2>/dev/null || true
mkdir -p "$OUTDIR"
mv "$OUTDIR/.startup-log.txt" "$OUTDIR/startup-log.txt"
mv "$OUTDIR/.frame-log.txt" "$OUTDIR/frame-log.txt"
mv "$OUTDIR/.meminfo.txt" "$OUTDIR/meminfo.txt"
"$ADB" -s "$SERIAL" exec-out screencap -p > "$OUTDIR/screenshot.png" 2>/dev/null || true

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
REPORT="$OUTDIR/arm64-$STAMP.md"
APK_SHA="$(sha256sum "$APK" | cut -d' ' -f1)"

MODEL="$MODEL" MANUFACTURER="$MANUFACTURER" DEVICE="$DEVICE" SOC="$SOC" \
SOC_VENDOR="$SOC_VENDOR" ANDROID="$ANDROID" SDK="$SDK" FINGERPRINT="$FINGERPRINT" \
EGL="$EGL" RESOLUTION="$RESOLUTION" DENSITY="$DENSITY" SERIAL="$SERIAL" \
APK="$APK" APK_SHA="$APK_SHA" SECS="$SECS" REPORT="$REPORT" OUTDIR="$OUTDIR" \
python3 - <<'PY'
import os, re, statistics
env = os.environ
def lines(path):
    try: return open(path, errors="replace").read().splitlines()
    except OSError: return []
startup = lines(os.path.join(env["OUTDIR"], "startup-log.txt"))
frames = [l for l in lines(os.path.join(env["OUTDIR"], "frame-log.txt")) if "frame report" in l]
mem = "\n".join(lines(os.path.join(env["OUTDIR"], "meminfo.txt")))
fps, ms, draws, verts, tris = [], [], [], [], []
for line in frames:
    m = re.search(r"fps=([0-9.]+), avg_frame_ms=([0-9.]+).*draw_calls=([0-9]+), verts=([0-9]+), tris=([0-9]+)", line)
    if m:
        fps.append(float(m.group(1))); ms.append(float(m.group(2)))
        draws.append(int(m.group(3))); verts.append(int(m.group(4))); tris.append(int(m.group(5)))
if not fps:
    raise SystemExit("FAIL: no BREAD-frame reports; refusing to fabricate a result")
adapter = next((l for l in startup if "wgpu adapter acquired" in l), "")
mesh = next((l for l in startup if "initial world meshes uploaded" in l), "")
light = next((l for l in startup if "world lighting applied" in l), "")
pss = None
for line in mem.splitlines():
    m = re.search(r"TOTAL(?: PSS)?\s*:?\s*([0-9,]+)", line)
    if m: pss = m.group(1)
def field(s, name):
    m = re.search(name + r"=([^,\s]+)", s)
    return m.group(1) if m else "unknown"
report = f"""# BREAD ARM64 device benchmark

**Timestamp (UTC):** {os.popen('date -u +%Y-%m-%dT%H:%M:%SZ').read().strip()}
**Device:** {env['MANUFACTURER']} {env['MODEL']} ({env['DEVICE']}), serial `{env['SERIAL']}`
**SoC:** {env['SOC_VENDOR']} {env['SOC']}
**Android:** {env['ANDROID']} (SDK {env['SDK']})
**Build fingerprint:** `{env['FINGERPRINT']}`
**EGL hardware property:** `{env['EGL']}`
**Resolution/density:** `{env['RESOLUTION']}` / `{env['DENSITY']}`
**Rendering backend (wgpu log):** `{adapter.strip() or 'unknown'}`
**APK:** `{env['APK']}` (sha256 `{env['APK_SHA']}`)
**Steady-state window:** {env['SECS']} s

## CPU-side frame pacing (BREAD-frame logs)

- samples: **{len(fps)}**
- fps: avg **{statistics.mean(fps):.2f}**, min **{min(fps):.2f}**, max **{max(fps):.2f}**
- avg_frame_ms: avg **{statistics.mean(ms):.2f}**, min **{min(ms):.2f}**, max **{max(ms):.2f}**
- draw calls: {sorted(set(draws))}; verts: {sorted(set(verts))}; tris: {sorted(set(tris))}

`avg_frame_ms` is the CPU-side frame interval logged by the engine. **It is not
GPU execution time.**

## GPU execution time

**NOT MEASURED.** BREAD has no GPU timestamp queries. Collect GPU time separately
with Perfetto GPU counters or Android GPU Inspector on this device; record the
tool, trace path and method here. Do not substitute `avg_frame_ms` or SwiftShader
numbers for GPU time.

## Startup work (same process, first frames)

- `{mesh.strip() or 'initial mesh log missing'}`
- `{light.strip() or 'lighting log missing'}`

## Memory

- TOTAL PSS: **{pss or 'unknown'}**

## Artifacts

- `startup-log.txt`, `frame-log.txt`, `meminfo.txt`, `screenshot.png` in `{env['OUTDIR']}`

## Caveats

- Physical-device CPU frame pacing, not a GPU benchmark.
- Thermal state, charging, screen brightness and background apps affect results;
  run the documented 3-run protocol.
- Do not compare these numbers with SwiftShader/AVD figures.
"""
open(env["REPORT"], "w").write(report)
print(report)
PY

echo "Report: $REPORT"
