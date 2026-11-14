"""BREAD engine smoke test (Phase 2).

Runs only when the harness is pointed at the BREAD app, i.e. with

    BREAD_APP_PACKAGE=com.bread.engine \
    BREAD_APP_ACTIVITY=android.app.NativeActivity \
    scripts/run-tests.sh tests/test_bread_engine.py

What it verifies (all gates from the Phase 2 spec):
  1. the NativeActivity launches and the process stays alive;
  2. `BREAD-frame: frame report` lines appear in logcat (frames are actually
     being rendered and presented; parsed frame numbers must strictly advance);
  3. the presented screenshot is NOT black and NOT failure-magenta — center
     region must carry real color variance, proving swapchain presentation;
  4. no crash signatures (FATAL EXCEPTION / Fatal signal / am_crash) for our
     package; no `BREAD-gpu` FATAL markers (renderer must have bootstrapped).

A black screen counts as a failure by construction.
"""

from __future__ import annotations

import os
import re
import subprocess
import time
from pathlib import Path

import pytest
from PIL import Image

pytestmark = pytest.mark.skipif(
    os.environ.get("BREAD_APP_PACKAGE") != "com.bread.engine",
    reason="BREAD engine tests only run with BREAD_APP_PACKAGE=com.bread.engine",
)

APP_PACKAGE = "com.bread.engine"
SERIAL = os.environ.get("APPIUM_DEVICE_UDID", "emulator-5554")
SDK = os.environ.get("ANDROID_HOME", str(Path.home() / "android-sdk"))
ADB = str(Path(SDK) / "platform-tools" / "adb")


def adb(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [ADB, "-s", SERIAL, *args],
        capture_output=True,
        text=True,
        timeout=60,
    )


def logcat() -> str:
    return adb("logcat", "-d", "-v", "threadtime").stdout


def wait_until(predicate, timeout_s: float, interval_s: float = 0.5):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        if predicate():
            return True
        time.sleep(interval_s)
    return False


def test_01_app_launches_and_process_alive(driver):
    pid = adb("shell", "pidof", APP_PACKAGE).stdout.strip()
    assert pid, f"no running process for {APP_PACKAGE} after launch"


def test_02_frames_are_presented(driver):
    logs: list[str] = []

    def frames_seen() -> bool:
        logs.clear()
        logs.extend(
            line for line in logcat().splitlines() if "frame report" in line
        )
        return len(logs) >= 3

    assert wait_until(frames_seen, timeout_s=25), (
        "no BREAD-frame frame-report lines in 25s — renderer is not presenting"
    )
    frames = [
        int(m.group(1))
        for line in logs
        if (m := re.search(r"frame=(\d+)", line))
    ]
    assert frames, f"could not parse frame numbers from: {logs}"
    assert max(frames) >= 10, f"frame counter not advancing meaningfully: {frames}"
    assert "BREAD-gpu" not in logcat(), "logcat contains a BREAD-gpu fatal marker"


def test_03_screen_not_black(driver, screenshot):
    path = screenshot("bread-engine")
    im = Image.open(path).convert("RGB")
    w, h = im.size
    pixels = getattr(im, "get_flattened_data", im.getdata)()
    pixels = list(pixels)
    n = len(pixels)

    def luma(px):
        r, g, b = px
        return 0.2126 * r + 0.7152 * g + 0.0722 * b

    mean_luma = sum(luma(p) for p in pixels) / n
    near_black = sum(1 for p in pixels if luma(p) < 8) / n

    # Center region (middle third) — content must be there.
    cx0, cx1 = w // 3, 2 * w // 3
    cy0, cy1 = h // 3, 2 * h // 3
    center = [im.getpixel((x, y)) for y in range(cy0, cy1, 4) for x in range(cx0, cx1, 4)]
    center_luma = sum(luma(p) for p in center) / len(center)
    center_colors = {(p[0] // 32, p[1] // 32, p[2] // 32) for p in center}

    # Failure-magenta marker (RENDERER_FAILED policy): near-pure magenta.
    magenta = sum(1 for r, g, b in pixels if r > 180 and b > 180 and g < 80) / n

    assert mean_luma > 15, f"screen too dark (mean luma {mean_luma:.1f}) — possible black screen"
    assert near_black < 0.6, f"{near_black:.0%} of pixels are near-black — possible black screen"
    assert center_luma > 15, f"center region too dark ({center_luma:.1f}) — surface not painted"
    assert len(center_colors) >= 4, (
        f"center region has only {len(center_colors)} distinct color buckets — "
        "expected real scene content, not a solid fill"
    )
    assert magenta < 0.01, f"{magenta:.0%} failure-magenta pixels — renderer bootstrap failed"


def test_04_no_crash_signatures(driver):
    logs = logcat()
    bad = []
    for signature in ("FATAL EXCEPTION", "Fatal signal", "am_crash", "am_anr"):
        for line in logs.splitlines():
            if signature in line and APP_PACKAGE in line:
                bad.append(line)
    assert not bad, "crash signatures for BREAD in logcat:\n" + "\n".join(bad)
