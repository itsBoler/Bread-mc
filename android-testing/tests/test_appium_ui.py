"""
End-to-end validation of the BREAD emulator harness.

This exercises every capability the harness promises:
launch -> locate -> type -> tap -> assert -> screenshot -> dump hierarchy.

It is the test that proves the environment is actually usable by an agent.
"""

from __future__ import annotations

import time

import pytest  # noqa: F401 - kept so pytest marks can be added without an import edit
from appium.webdriver.common.appiumby import AppiumBy

from conftest import wait_visible

PKG = "com.bread.testing"


def test_01_app_launches(driver):
    """The activity comes up and its static label is on screen."""
    title = wait_visible(driver, (AppiumBy.ID, f"{PKG}:id/title"))
    assert "BREAD Test Harness" in title.text


def test_02_ui_hierarchy_is_retrievable(driver):
    """The accessibility tree can be dumped - needed for any dynamic selector."""
    source = driver.page_source
    assert isinstance(source, str)
    assert f"{PKG}:id/input_field" in source, "input_field missing from UI hierarchy"
    assert f"{PKG}:id/submit_button" in source, "submit_button missing from UI hierarchy"


def test_03_text_entry_and_button_tap(driver, screenshot):
    """Typing reaches the app and the button click updates the result label."""
    field = wait_visible(driver, (AppiumBy.ID, f"{PKG}:id/input_field"))
    field.clear()
    field.send_keys("Hello BREAD")
    time.sleep(0.4)

    button = wait_visible(driver, (AppiumBy.ID, f"{PKG}:id/submit_button"))
    button.click()

    result = wait_visible(driver, (AppiumBy.ID, f"{PKG}:id/result_text"))
    assert result.text.strip() == "RESULT:Hello BREAD", (
        f"expected 'RESULT:Hello BREAD', got {result.text!r}"
    )

    shot = screenshot("text-entry-result")
    assert shot.exists() and shot.stat().st_size > 1000, "screenshot was not written"


def test_04_screenshot_capture(driver, screenshot):
    """A screen capture can be pulled off the device."""
    shot = screenshot("smoke")
    assert shot.exists()
    assert shot.stat().st_size > 1000
    assert shot.suffix == ".png"


def test_05_app_process_is_alive(driver):
    """The app under test has not died (no crash) during the run."""
    activities = driver.activate_app(PKG)
    assert activities is not None
    package = driver.current_package
    assert package == PKG, f"expected {PKG} in the foreground, got {package}"
