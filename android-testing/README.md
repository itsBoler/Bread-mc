# BREAD — Android Emulator Test Harness

An autonomous, headless Android emulator + Appium UI testing pipeline that an
OpenCode agent can drive end-to-end with a single command:

```bash
android-testing/scripts/run-all.sh
```

That one command builds (or takes) an APK, starts the headless emulator, waits
for boot, installs the APK, runs the UI test suite, captures screenshots,
collects and scans logcat for crashes, and writes a machine-readable + human-
readable report.

```
BUILD APK -> START EMULATOR -> WAIT FOR BOOT -> INSTALL APK -> LAUNCH APP
          -> RUN UI TESTS -> SCREENSHOTS -> COLLECT LOGS -> ANALYZE -> REPORT
```

Exit code is `0` only when every stage succeeded and logcat is free of crash
signatures — so agents can branch on `$?`.

---

## Directory layout

```
android-testing/
├── README.md                 # this file
├── pytest.ini                # pytest discovery config
├── .gitignore                # reports/, *.apk, build/, .state/ are never committed
├── config/
│   └── emulator.env          # single source of truth for all scripts
├── scripts/
│   ├── lib.sh                # shared helpers (logging, adb/emulator wrappers, boot wait)
│   ├── setup.sh              # one-shot idempotent installer
│   ├── start-emulator.sh     # boot (or reuse) the headless AVD, wait for boot
│   ├── stop-emulator.sh      # graceful shutdown (--force, --all for Appium too)
│   ├── install-apk.sh        # adb install with automatic signature-conflict recovery
│   ├── run-tests.sh          # Appium/pytest runner + JUnit XML + report
│   ├── collect-logs.sh       # logcat dump, crash scan, dumpsys
│   ├── build-test-apk.sh     # build the minimal validation APK (no Gradle)
│   └── run-all.sh            # the full pipeline, one command
├── tests/
│   ├── conftest.py           # Appium/UiAutomator2 session fixture + screenshot helper
│   ├── test_appium_ui.py     # validation suite (5 tests)
│   └── testdata/             # minimal API-34 validation app (sources only in git)
├── reports/                  # generated: screenshots/, logs/, run-<id>/, junit.xml, test-report.txt
└── .state/                   # generated: pid files (gitignored)
```

Generated artefacts (`reports/`, `tests/testdata/build/`, `*.apk`, `.state/`)
are gitignored on purpose.

---

## Environment requirements

| Requirement | This Codespace |
|---|---|
| OS | Ubuntu 24.04.5 LTS, kernel 6.8.0-1070-azure |
| CPU | 2× AMD EPYC 7763 (x86_64) |
| RAM | 7.8 GB total (≈2.1 GB available with everything running) |
| Disk | overlay / 32 GB; ≈13 GB free after SDK install |
| KVM | `/dev/kvm` present, root-owned `crw-rw----` (gid 109) — ACL granted to user |
| Java | Microsoft OpenJDK (21.0.13 used for builds; >21 works via `android_java_home`) |
| Python | 3.14.2 (harness venv at `~/android-testing-venv`) |
| Node | v24.22.2, npm 11.19.1 |
| sudo | passwordless (needed for apt packages + `/dev/kvm` ACL) |

**Nothing here assumes a graphical desktop.** The emulator runs with
`-no-window -no-audio -gpu swiftshader` and renders via SwiftShader (CPU)
graphics; there is no X11/Wayland dependency.

> **`/dev/kvm` caveat:** KVM device nodes in containers are often present but
> not writable by the session user. `setup.sh` proves acceleration by *opening*
> the device (not by checking existence) and, if needed, runs
> `sudo setfacl -m u:<user>:rw /dev/kvm`. If the node is missing entirely or
> sudo is unavailable, the emulator falls back to `-accel off`, which is
> prohibitively slow — treat that as a blocker, not a working setup.

---

## Installation

```bash
android-testing/scripts/setup.sh          # idempotent; safe to re-run
```

What it does (skipping what already exists):

1. **`/dev/kvm`** — open test + ACL grant (`sudo setfacl`). This is the only
   step that needs sudo for KVM.
2. **System libraries** the headless emulator still needs (`libpulse0`,
   `libnss3`, `libxkbfile1`, GL/Vulkan libs, `acl`). No Android Studio, no
   desktop environment.
3. **Android SDK** into `~/android-sdk` (override with `ANDROID_HOME`):
   command-line tools → platform-tools → emulator → `platforms;android-34` →
   `build-tools;34.0.0` → `system-images;android-34;default;x86_64` (~2.5 GB).
4. **AVD `bread_test`** (see below) — recreated from scratch each run for a
   deterministic configuration.
5. **Appium 3** (`npm install -g appium@3`) + `uiautomator2` driver, and a
   Python venv at `~/android-testing-venv` with `Appium-Python-Client`,
   `selenium`, `pytest`.
6. Writes `~/.config/opencode/env.sh` with the `ANDROID_HOME`/PATH exports
   (not sourced automatically — see "Using from OpenCode").

Disk cost: SDK ≈ 3.0 GB, AVD ≈ 0.9 GB, venv ≈ 80 MB.

---

## Emulator configuration

| Setting | Value | Rationale |
|---|---|---|
| Name / profile | `bread_test` / pixel_5 | stable identity for scripts |
| API / ABI | 34 / x86_64 | KVM-capable on this host |
| System image | `android-34;default;x86_64` | AOSP default (no Google Play / gapps) — smaller, no Play services to crash-loop |
| AVD RAM | **2048 MB** (config.ini caps at 2 GB; the emulator may raise it to ~2.5 GB) | leaves ~5 GB for host + Appium + IDE |
| vCPUs | 2 | matches the host; the emulator itself warns 4 would be nicer |
| Data partition | 2048 MB | |
| Display | 720×1280 @ 320dpi | smaller canvas = far less software-rendering work |
| GPU | `swiftshader` | no host GPU in Codespaces; CPU-side GL via SwiftShader |
| Headless | `-no-window -no-audio` | no X server required |
| Snapshots | `-no-snapshot-save`, cold-ish boots | deterministic state; no stale quick-boot image masking failures |
| Sensors/audio/camera | disabled | fewer background services, faster boot |

Edit `config/emulator.env` to change any of this (`AVD_RAM_MB`,
`EMULATOR_PORT`, `APPIUM_PORT`, etc.). Scripts source it; overrides are plain
environment variables, e.g. `AVD_RAM_MB=1536 scripts/start-emulator.sh`.

---

## Usage

> **First, once per shell:** `source ~/.config/opencode/env.sh`
> (adds the SDK to `PATH` and sets `ANDROID_HOME`). The harness scripts work
> without it — they resolve the SDK from `ANDROID_HOME`/defaults — but your
> own ad-hoc `adb`/`emulator` invocations will want it.

### Start / stop the emulator

```bash
scripts/start-emulator.sh            # boot, reuse if already up
scripts/start-emulator.sh --cold     # ignore snapshots
scripts/start-emulator.sh --wipe-data
scripts/stop-emulator.sh             # graceful adb emu kill
scripts/stop-emulator.sh --all       # also stop Appium
scripts/stop-emulator.sh --force     # SIGKILL
```

Reads back: serial, `emulator -accel-check`, guest RAM
(`/proc/meminfo`), Android version, boot time.

### Install an APK

```bash
scripts/install-apk.sh path/to/app.apk
scripts/install-apk.sh app.apk --uninstall-first
```

Detects the package + launchable activity from `aapt2 dump badging`, prints
`PACKAGE=…` / `ACTIVITY=…` (consumable by `eval`/`grep`), and
**automatically recovers** from `INSTALL_FAILED_UPDATE_INCOMPATIBLE` by
uninstalling + reinstalling. Prints verification against `pm path`.

### Run the UI tests

```bash
scripts/run-tests.sh                     # everything in tests/
scripts/run-tests.sh tests/test_appium_ui.py
scripts/run-tests.sh --no-appium         # reuse a running Appium server
```

Starts Appium on `127.0.0.1:4723` if needed, clears the logcat buffer before
the run (so crash detection covers exactly this run), pipes JUnit XML to
`reports/junit.xml`, and a human-readable summary to `reports/test-report.txt`.

### The whole pipeline (what the agent actually calls)

```bash
scripts/run-all.sh                     # build validation APK + full test cycle
scripts/run-all.sh path/to/your.apk    # test your own APK instead
scripts/run-all.sh --no-emulator       # if the emulator is already running
scripts/run-all.sh --stop              # also stop the emulator at the end
```

> **For OpenCode agents:** `android-testing/scripts/run-all.sh` is the
> definition of done for "emulator works". Do not re-implement the steps by
> hand; call it and read `reports/test-report.txt`, `reports/junit.xml`, and
> `reports/logs/crash-summary.txt`.

### Screenshots

* During pytest: the `screenshot` fixture saves PNGs to
  `reports/screenshots/<name>-<timestamp>.png`.
* Ad-hoc: `scripts/collect-logs.sh` always takes one; or manually
  `adb -s emulator-5554 exec-out screencap -p > shot.png`.

### Log inspection / crash detection

```bash
scripts/collect-logs.sh --package com.your.app
```

Outputs into `reports/logs/`:

| File | Contents |
|---|---|
| `logcat-full.txt` | entire `logcat -b all` dump |
| `logcat-crash.txt` | lines matching crash signatures |
| `crash-summary.txt` | verdict + surrounding context + whether the app process is alive |
| `dumpsys.txt` | activity processes + meminfo |

Verdicts: `CLEAN` (no crash signatures; app may still be legitimately stopped
after the test session ends — that is **not** a crash), `CRASH_DETECTED`,
(or non-zero exit) if nothing could be collected.

The scan matches **generic** signatures anywhere (`FATAL EXCEPTION`,
`Fatal signal`, `Fatal backtrace`, `am_crash:`, `am_anr:`, `ANR in`) and is
deliberately tolerant of emulator background noise (`Process … has died`
messages from SystemUI/WebViewLoader are common and benign).

---

## Adapting for the BREAD app

1. Point the harness at your build output instead of the validation APK:
   `scripts/run-all.sh path/to/bread-debug.apk`.
2. Or bake defaults into `config/emulator.env` / pass per-run:
   `BREAD_APP_PACKAGE=com.bread.engine BREAD_APP_ACTIVITY=com.bread.engine.MainActivity BREAD_APP_APK=path/to/app.apk scripts/run-tests.sh`.
3. Write your UI tests in `tests/test_*.py` using the fixtures in
   `conftest.py` (`driver`, `screenshot`, `wait_visible`). Mirror the
   validation suite's approach: identify elements by `resource-id`, wait for
   visibility, assert, then screenshot.

The validator app exists only to prove the pipeline; delete
`tests/testdata/` and `scripts/build-test-apk.sh` if you never want it, the
rest works unchanged.

---

## Troubleshooting

| Symptom | Likely cause / fix |
|---|---|
| `Permission denied: /dev/kvm` | Re-run `setup.sh` (it does `sudo setfacl`). Opening the device is the real test — existence is not enough. |
| Emulator starts but boot never completes | Check `reports/logs/emulator.log`. RAM starvation (guest needs ~2.5 GB) or a missing system lib are the usual causes. `free -h` and `ldd $(.../emulator)` vs. the lib list in `setup.sh`. |
| `INSTALL_FAILED_UPDATE_INCOMPATIBLE` | Two APKs signed with different debug keys. Harmless with this harness (`install-apk.sh` auto-uninstalls and retries). Never deletes user data beyond the app. |
| Crash verdict `CRASH_DETECTED` but tests passed | Read `reports/logs/crash-summary.txt` — Appium stops the app when the session ends (fine), but that's not a signature match. If you see real `FATAL EXCEPTION` lines for your package, that's a genuine bug to fix. |
| Appium connection refused | `appium --version` must print 3.x; `scripts/run-all.sh` starts it automatically, `--no-appium` assumes you started it yourself on `APPIUM_PORT`. |
| `d8` NPEs on `*$1.class` (JDK 21+javac 8 target) | Known d8 8.2.2 wart on anonymous synthetic classes. Keep app source free of anonymous `new OnClickListener(){}` classes (the validator app implements the interface instead). |
| Emulator says "will run better with 4 cores" | Cosmetic warning; unavoidable on a 2-vCPU host. CPU accel (KVM) is doing the heavy lifting, and the GPU work is handed to SwiftShader. |
| `WebViewLoader-x86_64 has died` in logcat | Normal on boot; not your app; excluded from crash verdicts only when you pass `--package` — always pass it. |
| Fresh Codespace | `/dev/kvm` permissions reset. Just re-run `scripts/setup.sh`. |
| Codespace restart | `~/android-sdk` survives (home is persistent); open the repo and re-run `setup.sh` to restore the ACL, or it fails open to `-accel off` (abort, don't trust it). |

---

## Resource limitations (measured)

| Resource | Measured |
|---|---|
| Host | 2 vCPU AMD EPYC 7763, 7.8 GB RAM, no swap (!) |
| Guest RAM | Config requests 2048 MB; the emulator bumps it to 2560 MB (`config.ini` `hw.ramSize=2048`, guest `/proc/meminfo` ≈ 2475 MB) |
| Emulator process RSS | ≈ **2.6 GB** |
| Disk — SDK | 3.0 GB (`~/android-sdk`) |
| Disk — AVD | 857 MB |
| Disk — venv | 79 MB |
| Cold boot to "ready" | ≈ **60–70 s** (adb connects at ~20 s, boot completes ~55 s) |
| Warm/reuse boot | ≈ **2–5 s** |
| `run-all.sh` total | ≈ **2 min** cold end-to-end (build 4 s + boot 65 s + tests 16 s + logs 2 s) |
| Test suite | 5 tests, ≈ **15 s** |

This host has **no swap** — running the emulator alongside a full Android
Studio + Gradle build is not viable; the harness deliberately avoids both.
Do not raise `AVD_RAM_MB` above 2560.

---

## Hardware acceleration — honest status

* **CPU emulation: hardware-accelerated (KVM).** Verified two ways: the QEMU
  process is launched with `-accel on`, and `open(2)` of `/dev/kvm` succeeds
  after the ACL grant. `emulator -accel-check` prints `KVM (version 12) is
  installed and usable`.
* **GPU/graphics: software (SwiftShader).** The Codespace exposes no GPU, so
  all rendering goes through SwiftShader — slow but correct, and enough for a
  UI-test canvas. This is **not** hardware graphics acceleration.
* If KVM is lost entirely (host change / Codespace relocation), the harness
  will *not* silently claim success — `start-emulator.sh` prints a warning and
  falls back to `-accel off`; the pipeline will still likely pass but take
  ~10× longer. Verify with `scripts/start-emulator.sh` output and
  `emulator -accel-check`.

---

## Known limitations

* UI tests are for the validation app by default; BREAD itself must be wired in
  via the `BREAD_APP_*` variables (see above) and will need its own resource-ids.
* Crash detection is signature-based; it will catch Java/native crashes of the
  guest but not silent GL corruption or SwiftShader-specific rendering bugs.
* No Google Play services — intentional; if the app needs gapps, switch the
  system image to a `google_apis` variant and accept the extra size.
* The AVD is recreated on every `setup.sh` run; any in-guest app data is wiped.
* Reports accumulate in `reports/` (gitignored); clean with
  `rm -rf reports/run-* reports/logs/* reports/screenshots/*`.
