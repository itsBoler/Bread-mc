"""
Shared pytest fixtures for the BREAD Android UI test harness.

The whole suite talks to a single Appium server (started by
scripts/run-tests.sh) over a single UiAutomator2 session.
"""

from __future__ import annotations

import base64
import io
import os
import subprocess
import time
from pathlib import Path

import pytest
from appium import webdriver
from appium.options.android import UiAutomator2Options
from appium.webdriver.common.appiumby import AppiumBy
from PIL import Image
from selenium.webdriver.support import expected_conditions as EC
from selenium.webdriver.support.ui import WebDriverWait

# --- Configuration from the environment -------------------------------------
APPIUM_SERVER = os.environ.get("APPIUM_SERVER_URL", "http://127.0.0.1:4723")
DEVICE_UDID = os.environ.get("APPIUM_DEVICE_UDID", "emulator-5554")
DEVICE_NAME = os.environ.get("APPIUM_DEVICE_NAME", "Android Emulator")
PLATFORM_VERSION = os.environ.get("APPIUM_PLATFORM_VERSION", "14")
APP_PACKAGE = os.environ.get("BREAD_APP_PACKAGE", "com.bread.testing")
APP_ACTIVITY = os.environ.get("BREAD_APP_ACTIVITY", "com.bread.testing/.MainActivity")
APP_APK = os.environ.get("BREAD_APP_APK", "")

SCREENSHOTS_DIR = Path(
    os.environ.get("BREAD_SCREENSHOTS_DIR", "./reports/screenshots")
)
REPORTS_DIR = Path(os.environ.get("BREAD_REPORTS_DIR", "./reports"))

DEFAULT_TIMEOUT = int(os.environ.get("BREAD_UI_TIMEOUT", "30"))


def _build_options() -> UiAutomator2Options:
    opts = UiAutomator2Options()
    opts.platform_name = "Android"
    opts.automation_name = "UiAutomator2"
    opts.device_name = DEVICE_NAME
    opts.platform_version = PLATFORM_VERSION
    opts.udid = DEVICE_UDID
    opts.new_command_timeout = 300
    opts.auto_grant_permissions = True
    opts.set_capability("appium:adbExecTimeout", 120_000)
    opts.set_capability("appium:disableWindowAnimation", True)
    opts.set_capability("appium:skipDeviceInitialization", False)
    opts.set_capability("appium:ignoreUnimportantViews", False)
    opts.set_capability("appium:waitForIdleTimeout", 500)

    if APP_APK and Path(APP_APK).is_file():
        # Let Appium install the APK itself.
        opts.set_capability("appium:app", str(Path(APP_APK).resolve()))
        opts.set_capability("appium:appPackage", APP_PACKAGE)
        opts.set_capability("appium:appActivity", APP_ACTIVITY)
    else:
        # The APK is already installed by scripts/install-apk.sh.
        opts.set_capability("appium:appPackage", APP_PACKAGE)
        opts.set_capability("appium:appActivity", APP_ACTIVITY)
        opts.set_capability("appium:forceAppLaunch", True)
    return opts


@pytest.fixture(scope="session")
def driver():
    """A single UiAutomator2 session shared by the whole test session."""
    SCREENSHOTS_DIR.mkdir(parents=True, exist_ok=True)
    REPORTS_DIR.mkdir(parents=True, exist_ok=True)

    drv = webdriver.Remote(APPIUM_SERVER, options=_build_options())
    drv.implicitly_wait(2)
    try:
        yield drv
    finally:
        try:
            drv.quit()
        except Exception:  # noqa: BLE001 - teardown must never mask failures
            pass


@pytest.fixture
def wait(driver):
    """WebDriverWait preconfigured with the harness timeout."""
    return WebDriverWait(driver, DEFAULT_TIMEOUT)


@pytest.fixture
def screenshot(driver):
    """Helper that saves a PNG into reports/screenshots/ and returns its path."""

    def _mean_luma(png: bytes) -> float:
        im = Image.open(io.BytesIO(png)).convert("RGB")
        px = getattr(im, "get_flattened_data", im.getdata)()
        values = [0.2126 * r + 0.7152 * g + 0.0722 * b for r, g, b in px]
        return sum(values) / max(1, len(values))

    def _adb_screencap() -> bytes:
        sdk = os.environ.get("ANDROID_HOME", str(Path.home() / "android-sdk"))
        adb = str(Path(sdk) / "platform-tools" / "adb")
        return subprocess.run(
            [adb, "-s", DEVICE_UDID, "exec-out", "screencap", "-p"],
            capture_output=True,
            check=True,
            timeout=60,
        ).stdout

    def _ensure_foreground() -> None:
        # Appium occasionally captures the launcher after a native-surface
        # launch race; explicitly resume the activity before capture.
        adb = str(Path.home() / "android-sdk" / "platform-tools" / "adb")
        subprocess.run(
            [adb, "-s", DEVICE_UDID, "shell", "am", "start", "-n",
             f"{APP_PACKAGE}/{APP_ACTIVITY}"],
            capture_output=True,
            timeout=30,
        )
        time.sleep(1.0)

    def _shot(name: str) -> Path:
        stamp = time.strftime("%Y%m%d-%H%M%S")
        safe = "".join(c if c.isalnum() or c in "-_." else "_" for c in name)
        path = SCREENSHOTS_DIR / f"{safe}-{stamp}.png"
        _ensure_foreground()
        data = base64.b64decode(driver.get_screenshot_as_base64())

        # UiAutomator2 intermittently captures a black frame for the native
        # Vulkan surface even while frames are presenting. Fall back to a
        # direct screencap; if that is also black the caller still fails.
        try:
            if _mean_luma(data) < 4.0:
                direct = _adb_screencap()
                if _mean_luma(direct) > _mean_luma(data):
                    data = direct
        except Exception:  # noqa: BLE001 - capture fallback is best-effort
            pass

        path.write_bytes(data)
        return path

    return _shot


def wait_visible(driver, locator, timeout: int = DEFAULT_TIMEOUT):
    """Wait for an element to be present *and* visible."""
    return WebDriverWait(driver, timeout).until(
        EC.visibility_of_element_located(locator)
    )


__all__ = [
    "APP_ACTIVITY",
    "APP_PACKAGE",
    "DEFAULT_TIMEOUT",
    "EC",
    "AppiumBy",
    "wait_visible",
]
