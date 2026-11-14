# Environment Report — BREAD Development Host (GitHub Codespaces)

**Date:** 2026-11-14
**Method:** direct command-line verification this session; cross-checked against `android-testing/README.md` (measurements dated 2026-11-14) and `docs/minecraft-apk-feasibility-analysis.md`.

## 1. Host

| Resource | Value |
|---|---|
| OS | Ubuntu 24.04.x LTS, kernel 6.8.0-1070-azure |
| CPU | 2× AMD EPYC 7763 vCPUs (x86_64) |
| RAM | 7.8 GB total, **no swap**; ≈2.2 GB available with emulator running |
| Disk | 32 GB overlay, 13 GB available (58% used) |
| KVM | `/dev/kvm` present, `crw-rw----+ root 109` (ACL granted; `open(2)` succeeds) |
| Java | Microsoft OpenJDK 25.0.5 (21.0.13 used by harness builds per its README) |
| Python | 3.14.2 (harness venv `~/android-testing-venv` with Appium client + pytest) |
| Node | v24.22.2, npm 11.19.1 |
| cmake | 3.28.3 |
| ninja | **absent** |
| gcc/g++/make | present (`/usr/bin`) |

## 2. Android toolchain

| Component | State | Detail |
|---|---|---|
| SDK root | ✅ `~/android-sdk` (was `$ANDROID_HOME` in harness `env.sh`; not in default PATH) | contains `build-tools`, `cmdline-tools`, `emulator`, `platform-tools`, `platforms`, `system-images`, `licenses` |
| cmdline-tools | ✅ `latest/` | `sdkmanager` usable |
| platform-tools | ✅ | `adb` works; `emulator-5554` attached (see §4) |
| build-tools | ✅ `34.0.0` | `aapt2`, `d8`, `apksigner` |
| platforms | ✅ `android-34` only | Android 14 target |
| system-images | ✅ `android-34;default;x86_64` | AOSP default, no Google Play |
| AVD `bread_test` | ✅ exists, x86_64, KVM-accelerated, pixel_5 profile, 2048 MB guest RAM, SwiftShader GPU | running now |
| **NDK** | ❌ **absent** | no `~/android-sdk/ndk*` directories. Required for any Rust `cdylib` → APK packaging. Installable via `sdkmanager "ndk;<version>"` |
| ARM system images | ❌ not usable | QEMU2 on x86_64 refuses arm64 guests (verified fatal once; removed) |

## 3. Rust toolchain

| Component | State |
|---|---|
| `rustc` / `cargo` / `rustup` | ✅ installed 2026-11-14: **rustc 1.100.0** (stable), `aarch64-linux-android` + `x86_64-linux-android` targets |
| Components | rustfmt + clippy (clippy -D warnings clean on `--workspace --all-targets`) |
| Workspace MSRV | 1.85 (edition 2024) |

Installation plan (not executed yet — Phase 1 prerequisite): `rustup` + stable toolchain, targets `aarch64-linux-android` and `x86_64-linux-android` (for emulator smoke tests), plus `cargo-ndk` or Gradle-driven externalNativeBuild. See `implementation-plan.md` §Environment bootstrap.

## 4. Emulator status (verified this session)

```
adb devices -l
emulator-5554  device  product:sdk_phone64_x86_64 model:Android_SDK_built_for_x86_64 transport_id:1
emulator -list-avds → bread_test
```

- The harness validation suite passed earlier today (5/5, ~17 s) on this AVD.
- GPU rendering is **SwiftShader (CPU)** — usable for UI/startup validation, not representative of mobile GPU performance, and slow for real-time 3D.

## 5. ABI / build-target mismatch (critical)

- Final target: **arm64-v8a only** (per PRD/directive; Minecraft APK also arm64-only).
- This host and its emulator are **x86_64**; KVM cannot accelerate arm64 guests; no ARM translation layer is present.
- Consequences:
  1. BREAD's ARM64 APK cannot be installed/run on the Codespace emulator.
  2. A parallel **x86_64** BREAD build *can* be built, installed and smoke-tested on the AVD — but it exercises a different lib pipeline (and SwiftShader), so it validates "the app starts/renders", not "runs well on a phone".
  3. Any claim of on-device performance or GPU behavior requires the user's own ARM64 device (wireless ADB) or a cloud ARM64 runner (e.g. Oracle Ampere A1) — outside this environment today.

## 6. Network / external access

- GitHub reachable (repo remotes, GitHub org pages fetched).
- learn.microsoft.com reachable (creator docs live, updated 2026-11).
- wiki.bedrock.dev reachable.
- Mojang samples: already have local copy @ v1.26.60.5.

## 7. Licensing boundary (engineering constraint)

- Bedrock Samples: © Mojang AB, all rights reserved, governed by the Minecraft EULA — usable for study/local development; **not** to be redistributed inside a shipped BREAD APK.
- `minecraft-26-60.apk`: debug-signed; provenance unverified; **never executed, never repackaged, never shipped**.
- BREAD's distribution must eventually rely on user-supplied assets or its own/original assets.

## 8. Build reproducibility gaps

- No lockfile strategy yet (no Cargo workspace), no NDK pinned, no CI.
- `gradle` wrapper absent (no Android project), no `settings.gradle`.
- `ninja` absent (cmake falls back to make; Android Gradle Plugin typically uses ninja from SDK — usually bundled with AGP; verify at Phase 2).

## 9. Measured emulator facts worth reusing

From `android-testing/README.md` (measured 2026-11-14): cold boot ≈ 60–70 s; guest RAM ≈ 2475 MB; emulator RSS ≈ 2.6 GB; `run-all.sh` ≈ 2 min end-to-end; 5-test suite ≈ 15–17 s. AVD is recreated on each `setup.sh` (in-guest data wiped). Do not raise AVD RAM above 2560 MB.
